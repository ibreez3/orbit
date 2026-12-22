import base64
import importlib.util
import json
import os
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from unittest import mock

PLUGIN_MAIN = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "bin", "main.py"))
SPEC = importlib.util.spec_from_file_location("orbit_k8s_main", PLUGIN_MAIN)
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)


class K8sMockHandler(BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        return

    def do_GET(self):
        auth = self.headers.get("Authorization", "")
        if auth != "Bearer test-token":
            self.send_response(401)
            self.end_headers()
            self.wfile.write(json.dumps({"message": "unauthorized"}).encode())
            return
        if self.path == "/api/v1/namespaces":
            payload = {"items": [{"metadata": {"name": "default"}}, {"metadata": {"name": "app-web"}}, {"metadata": {"name": "kube-system"}}]}
        elif self.path.startswith("/api/v1/namespaces/app-web/pods"):
            payload = {"items": [{"metadata": {"name": "web-0", "namespace": "app-web"}, "spec": {"containers": [{"name": "app"}], "nodeName": "n1"}, "status": {"phase": "Running", "containerStatuses": [{"ready": True, "restartCount": 0}]}}]}
        elif self.path.startswith("/api/v1/namespaces/app-web/secrets"):
            payload = {"kind": "SecretList", "items": [{"kind": "Secret", "metadata": {"name": "db-pass", "namespace": "app-web"}, "data": {"password": "c2VjcmV0"}}]}
        else:
            self.send_response(404)
            self.end_headers()
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(payload).encode())


class TestK8sPlugin(unittest.TestCase):
    def test_ssh_command_quoting_and_flag_injection_guard(self):
        cluster = {"id": "c1", "name": "prod", "mode": "ssh_kubectl", "serverId": "s1", "context": "ctx-a"}
        cmd = MOD.build_ssh_kubectl_cmd(cluster, ["get", "pod", "-n", "app-web", "-o", "json"])
        self.assertIn("--context ctx-a", cmd)
        self.assertIn("get pod -n app-web -o json", cmd)
        with self.assertRaises(ValueError):
            MOD.validate_ns("--all-namespaces")
        with self.assertRaises(ValueError):
            MOD.validate_name("-f")
        with self.assertRaises(ValueError):
            MOD.normalize_kind("pod,secret")
        with self.assertRaises(ValueError):
            MOD.normalize_kind("v1/secret")

    def test_secondary_policy_guard_and_secret_masking(self):
        policy = {
            "accessMode": "read_only",
            "allowedScopes": ["app-*"],
            "deniedScopes": ["kube-system"],
            "deniedReadResources": ["secret"],
            "deniedWriteResources": ["secret", "node"],
        }
        MOD.check_policy_context(policy, namespace="app-web", kind="pod", mode="read")
        with self.assertRaises(PermissionError):
            MOD.check_policy_context(policy, namespace="kube-system", kind="pod", mode="read")
        with self.assertRaises(PermissionError):
            MOD.check_policy_context(policy, all_namespaces=True, kind="pod", mode="read")
        with self.assertRaises(PermissionError):
            MOD.check_policy_context(policy, namespace="app-web", kind="sec", mode="read")
        with self.assertRaises(PermissionError):
            MOD.check_policy_context(policy, namespace="app-web", kind="deployment", mode="write")
        masked = MOD.mask_secret_data({"kind": "Secret", "data": {"token": "abc"}, "stringData": {"pw": "123"}})
        self.assertEqual(masked["data"]["token"], "[MASKED]")
        self.assertEqual(masked["stringData"]["pw"], "[MASKED]")

    def test_local_rest_fallback_and_namespace_filtering(self):
        server = HTTPServer(("127.0.0.1", 0), K8sMockHandler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            cluster = {
                "id": "cls-local",
                "name": "local",
                "mode": "local_kube",
                "localAuthMode": "token",
                "apiServer": f"http://127.0.0.1:{port}",
                "knownNamespaces": [],
            }
            with mock.patch.object(MOD, "load_clusters", return_value=[cluster]), \
                 mock.patch.object(MOD, "secret_get", return_value="test-token"), \
                 mock.patch.object(MOD, "resolve_kubectl_bin", return_value=None):
                targets = MOD.handle_ai_list_targets()
                self.assertEqual(len(targets["targets"]), 1)
                self.assertEqual(targets["targets"][0]["id"], "cls-local")

                ns_res = MOD.handle_ai_invoke_tool({
                    "toolId": "k8s.listNamespaces",
                    "arguments": {"cluster": "cls-local"},
                    "policyContext": {"allowedScopes": ["app-*"], "deniedScopes": ["kube-system"]},
                })
                self.assertEqual(ns_res["namespaces"], ["app-web"])

                pod_res = MOD.handle_ai_invoke_tool({
                    "toolId": "k8s.get",
                    "arguments": {"cluster": "cls-local", "namespace": "app-web", "kind": "pod", "output": "table"},
                    "policyContext": {"allowedScopes": ["app-*"], "deniedScopes": ["kube-system"], "deniedReadResources": ["secret"]},
                })
                self.assertEqual(pod_res["items"][0]["name"], "web-0")

                with self.assertRaises(PermissionError):
                    MOD.handle_ai_invoke_tool({
                        "toolId": "k8s.get",
                        "arguments": {"cluster": "cls-local", "namespace": "app-web", "kind": "secret"},
                        "policyContext": {"allowedScopes": ["app-*"], "deniedReadResources": ["secret"]},
                    })

                sec_res = MOD.handle_ai_invoke_tool({
                    "toolId": "k8s.get",
                    "arguments": {"cluster": "cls-local", "namespace": "app-web", "kind": "secret", "output": "json"},
                    "policyContext": {"allowedScopes": ["app-*"], "deniedReadResources": []},
                })
                self.assertEqual(sec_res["data"]["items"][0]["data"]["password"], "[MASKED]")
        finally:
            server.shutdown()
            server.server_close()

    def test_temp_kubeconfig_cleaned_up_on_error(self):
        auth = {"apiServer": "https://127.0.0.1:6443", "bearerToken": "secret-tok", "insecureSkipTlsVerify": True}
        created = []
        orig_mkstemp = MOD.tempfile.mkstemp

        def spy_mkstemp(*args, **kwargs):
            fd, path = orig_mkstemp(*args, **kwargs)
            created.append(path)
            return fd, path

        cluster = {"id": "c-tmp", "name": "tmp", "mode": "local_kube", "localAuthMode": "token", "apiServer": "https://127.0.0.1:6443"}
        with mock.patch.object(MOD.shutil, "which", return_value="/usr/bin/kubectl"), \
             mock.patch.object(MOD, "secret_get", return_value="secret-tok"), \
             mock.patch.object(MOD.tempfile, "mkstemp", side_effect=spy_mkstemp), \
             mock.patch.object(MOD.subprocess, "run", side_effect=RuntimeError("boom")):
            with self.assertRaises(RuntimeError):
                MOD.run_kubectl(cluster, ["get", "pods"])
        self.assertEqual(len(created), 1)
        self.assertFalse(os.path.exists(created[0]))

    def test_mtls_kubeconfig_parse_yaml_accept_and_rollout_history(self):
        ca_pem = "-----BEGIN CERTIFICATE-----\nCA\n-----END CERTIFICATE-----\n"
        cert_pem = "-----BEGIN CERTIFICATE-----\nCERT\n-----END CERTIFICATE-----\n"
        key_pem = "-----BEGIN PRIVATE KEY-----\nKEY\n-----END PRIVATE KEY-----\n"
        raw_kc = (
            "apiVersion: v1\nkind: Config\nclusters:\n- cluster:\n"
            f"    certificate-authority-data: {base64.b64encode(ca_pem.encode()).decode()}\n"
            "    server: https://10.0.0.1:6443\n"
            "users:\n- user:\n"
            f"    client-certificate-data: {base64.b64encode(cert_pem.encode()).decode()}\n"
            f"    client-key-data: {base64.b64encode(key_pem.encode()).decode()}\n"
        )
        parsed = MOD.parse_simple_kubeconfig(raw_kc)
        self.assertEqual(parsed["apiServer"], "https://10.0.0.1:6443")
        self.assertEqual(parsed["caCert"], ca_pem)
        self.assertEqual(parsed["clientCert"], cert_pem)
        self.assertEqual(parsed["clientKey"], key_pem)

        with tempfile.TemporaryDirectory() as tmp:
            created_pems = []
            fake_ctx = mock.Mock()

            def spy_load(certfile):
                created_pems.append(certfile)
                self.assertTrue(os.path.isfile(certfile))
                with open(certfile, "r", encoding="utf-8") as fh:
                    body = fh.read()
                self.assertIn("CERT", body)
                self.assertIn("KEY", body)

            fake_ctx.load_cert_chain.side_effect = spy_load
            fake_resp = mock.MagicMock()
            fake_resp.__enter__.return_value.status = 200
            fake_resp.__enter__.return_value.read.return_value = b"apiVersion: v1\nkind: Pod\n"

            captured_req = []

            def spy_urlopen(req, context=None, timeout=20):
                self.assertEqual(len(created_pems), 1)
                self.assertFalse(os.path.exists(created_pems[0]))
                captured_req.append(req)
                return fake_resp

            with mock.patch.object(MOD, "DATA_DIR", tmp), \
                 mock.patch.object(MOD.ssl, "create_default_context", return_value=fake_ctx), \
                 mock.patch.object(MOD.urllib.request, "urlopen", side_effect=spy_urlopen):
                status, body = MOD.rest_request(parsed, "GET", "/api/v1/namespaces/baas/pods/p1", accept="application/yaml")
            self.assertEqual(status, 200)
            self.assertIn("kind: Pod", body)
            self.assertEqual(captured_req[0].headers.get("Accept"), "application/yaml")
            self.assertEqual(os.listdir(os.path.join(tmp, ".tmp")), [])

        def fake_rest(auth, method, path, **kwargs):
            if path == "/apis/apps/v1/namespaces/baas/deployments/api":
                return 200, json.dumps({
                    "metadata": {"uid": "dep-1", "annotations": {"deployment.kubernetes.io/revision": "2"}},
                    "status": {"observedGeneration": 2},
                })
            if path == "/apis/apps/v1/namespaces/baas/replicasets":
                return 200, json.dumps({
                    "items": [
                        {
                            "metadata": {
                                "name": "api-rs-1",
                                "ownerReferences": [{"uid": "dep-1"}],
                                "annotations": {"deployment.kubernetes.io/revision": "1"},
                            },
                            "spec": {"template": {"spec": {"containers": [{"image": "img:v1"}]}}},
                        },
                        {
                            "metadata": {
                                "name": "api-rs-2",
                                "ownerReferences": [{"uid": "dep-1"}],
                                "annotations": {"deployment.kubernetes.io/revision": "2"},
                            },
                            "spec": {"template": {"spec": {"containers": [{"image": "img:v2"}]}}},
                        },
                        {
                            "metadata": {
                                "name": "other-rs",
                                "ownerReferences": [{"uid": "dep-other"}],
                                "annotations": {"deployment.kubernetes.io/revision": "9"},
                            },
                            "spec": {"template": {"spec": {"containers": [{"image": "other:v9"}]}}},
                        },
                    ]
                })
            if path == "/api/v1/namespaces/baas/pods/p1":
                self.assertEqual(kwargs.get("accept"), "application/yaml")
                return 200, "apiVersion: v1\nkind: Pod\n"
            raise AssertionError(path)

        with mock.patch.object(MOD, "load_local_auth", return_value=parsed), \
             mock.patch.object(MOD, "rest_request", side_effect=fake_rest):
            hist = json.loads(MOD.run_rest_fallback({"id": "c1"}, ["rollout", "history", "deployment/api", "-n", "baas"]))
            self.assertEqual(hist["currentRevision"], "2")
            self.assertEqual([r["revision"] for r in hist["revisions"]], [1, 2])
            self.assertEqual(hist["revisions"][1]["images"], ["img:v2"])
            yaml_out = MOD.run_rest_fallback({"id": "c1"}, ["get", "pod", "p1", "-n", "baas", "-o", "yaml"])
            self.assertIn("kind: Pod", yaml_out)

    def test_multi_context_kubeconfig_and_name_after_server(self):
        cert1 = "CERT-1"
        key1 = "KEY-1"
        cert2 = "CERT-2"
        key2 = "KEY-2"
        raw_kc = (
            "apiVersion: v1\n"
            "kind: Config\n"
            "clusters:\n"
            "  - cluster:\n"
            "        server: https://10.1.101.85:6443\n"
            "    name: kubernetes\n"
            "  - cluster:\n"
            "        server: https://127.0.0.1:26443\n"
            "    name: orbstack\n"
            "contexts:\n"
            "  - context:\n"
            "        cluster: kubernetes\n"
            "        namespace: baas\n"
            "        user: kubernetes-admin\n"
            "    name: kubernetes-admin@kubernetes\n"
            "  - context:\n"
            "        cluster: orbstack\n"
            "        user: orbstack\n"
            "    name: orbstack\n"
            "current-context: kubernetes-admin@kubernetes\n"
            "users:\n"
            "  - name: kubernetes-admin\n"
            "    user:\n"
            f"        client-certificate-data: {base64.b64encode(cert1.encode()).decode()}\n"
            f"        client-key-data: {base64.b64encode(key1.encode()).decode()}\n"
            "  - name: orbstack\n"
            "    user:\n"
            f"        client-certificate-data: {base64.b64encode(cert2.encode()).decode()}\n"
            f"        client-key-data: {base64.b64encode(key2.encode()).decode()}\n"
        )
        parsed = MOD.parse_simple_kubeconfig(raw_kc)
        self.assertEqual(parsed["apiServer"], "https://10.1.101.85:6443")
        self.assertEqual(parsed["resolvedContext"], "kubernetes-admin@kubernetes")
        self.assertEqual(parsed["defaultNamespace"], "baas")
        self.assertEqual(parsed["clientCert"], cert1)
        self.assertEqual(parsed["clientKey"], key1)

        orb = MOD.parse_simple_kubeconfig(raw_kc, context_name="orbstack")
        self.assertEqual(orb["apiServer"], "https://127.0.0.1:26443")
        self.assertEqual(orb["resolvedContext"], "orbstack")
        self.assertEqual(orb["clientCert"], cert2)

        with self.assertRaises(ValueError):
            MOD.parse_simple_kubeconfig(raw_kc, context_name="missing-ctx")

    def test_resolve_kubectl_bin_gui_path_fallback(self):
        with mock.patch.object(MOD.shutil, "which", return_value=None), \
             mock.patch.object(MOD.os.path, "isfile", side_effect=lambda p: p == "/usr/local/bin/kubectl"), \
             mock.patch.object(MOD.os, "access", return_value=True):
            self.assertEqual(MOD.resolve_kubectl_bin({}), "/usr/local/bin/kubectl")

    def test_switch_add_mode_and_save_cluster_file_modes(self):
        store = {}
        secrets = {}

        def fake_get(key, default=None):
            return store.get(key, default)

        def fake_set(key, val):
            store[key] = val

        def fake_secret_set(key, val):
            secrets[key] = val

        def fake_secret_get(key):
            return secrets.get(key)

        with tempfile.TemporaryDirectory() as tmp:
            kc_path = os.path.join(tmp, "config.yaml")
            with open(kc_path, "w", encoding="utf-8") as fh:
                fh.write(
                    "apiVersion: v1\nkind: Config\n"
                    "clusters:\n- cluster:\n    server: https://10.1.101.85:6443\n  name: prod\n"
                    "contexts:\n- context:\n    cluster: prod\n    namespace: baas\n    user: u1\n  name: prod-ctx\n"
                    "current-context: prod-ctx\n"
                    "users:\n- name: u1\n  user:\n    token: tok-123\n"
                )
            with mock.patch.object(MOD, "storage_get", side_effect=fake_get), \
                 mock.patch.object(MOD, "storage_set", side_effect=fake_set), \
                 mock.patch.object(MOD, "secret_set", side_effect=fake_secret_set), \
                 mock.patch.object(MOD, "secret_get", side_effect=fake_secret_get), \
                 mock.patch.object(MOD, "fetch_namespaces", return_value=["default", "baas"]), \
                 mock.patch.object(MOD, "call_host", return_value={"servers": []}):
                sw = MOD.handle_panel_action({"actionId": "switch_add_mode", "payload": {"mode": "local_kubeconfig"}})
                form = [b for b in sw["panel"]["blocks"] if b.get("type") == "form"][-1]
                self.assertIn("kubeconfigFile", [f["key"] for f in form["fields"]])

                res1 = MOD.handle_panel_action({
                    "actionId": "save_cluster",
                    "payload": {"name": "local-kc", "kubeconfigFile": kc_path},
                })
                self.assertEqual(res1["toast"]["level"], "success")
                c1 = store["clusters"][0]
                self.assertEqual(c1["localAuthMode"], "kubeconfig_path")
                self.assertEqual(c1["kubeconfigPath"], kc_path)
                self.assertNotIn("apiServer", c1)
                self.assertEqual(store["ui_state"]["namespace"], "baas")

                MOD.handle_panel_action({"actionId": "switch_add_mode", "payload": {"mode": "local_inline"}})
                res2 = MOD.handle_panel_action({
                    "actionId": "save_cluster",
                    "payload": {"name": "inline-kc", "kubeconfigFile": kc_path},
                })
                self.assertEqual(res2["toast"]["level"], "success")
                c2 = store["clusters"][1]
                self.assertEqual(c2["localAuthMode"], "inline_kubeconfig")
                self.assertEqual(c2["resolvedApiServer"], "https://10.1.101.85:6443")
                self.assertEqual(c2["resolvedContext"], "prod-ctx")
                self.assertIn("tok-123", secrets[MOD.cluster_secret_key(c2["id"])])


if __name__ == "__main__":
    unittest.main()
