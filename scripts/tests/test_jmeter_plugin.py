import importlib.util
import json
import unittest
from pathlib import Path

MODULE_PATH = (
    Path(__file__).resolve().parents[2]
    / "orbit-rs"
    / "src"
    / "plugins"
    / "assets"
    / "jmeter"
    / "main.py"
)


def load_jmeter_module():
    spec = importlib.util.spec_from_file_location("orbit_jmeter_plugin", MODULE_PATH)
    module = importlib.util.module_from_spec(spec)
    assert spec and spec.loader
    spec.loader.exec_module(module)
    return module


jm = load_jmeter_module()


class JMeterPluginTests(unittest.TestCase):
    def test_parse_props_valid_comments_and_invalid_key(self):
        text = """
        # comment line

        targetHost = 10.0.0.8
        app.mode=canary
        token=abc=def==
        """
        self.assertEqual(
            jm.parse_props(text),
            [("targetHost", "10.0.0.8"), ("app.mode", "canary"), ("token", "abc=def==")],
        )
        with self.assertRaises(ValueError) as ctx:
            jm.parse_props("ok=1\nbad key;rm=2")
        self.assertIn("2", str(ctx.exception))

    def test_parse_statistics(self):
        fixture = json.dumps(
            {
                "Total": {
                    "transaction": "Total",
                    "sampleCount": 1200,
                    "errorCount": 3,
                    "errorPct": 0.25,
                    "meanResTime": 45.2,
                    "medianResTime": 40.0,
                    "minResTime": 2.0,
                    "maxResTime": 900.0,
                    "pct1ResTime": 80.0,
                    "pct2ResTime": 120.5,
                    "pct3ResTime": 350.0,
                    "throughput": 20.0,
                    "receivedKBytesPerSec": 102.4,
                    "sentKBytesPerSec": 12.8,
                },
                "GET /api/orders": {
                    "transaction": "GET /api/orders",
                    "sampleCount": 1200,
                    "errorCount": 3,
                    "errorPct": 0.25,
                    "meanResTime": 45.2,
                    "medianResTime": 40.0,
                    "minResTime": 2.0,
                    "maxResTime": 900.0,
                    "pct1ResTime": 80.0,
                    "pct2ResTime": 120.5,
                    "pct3ResTime": 350.0,
                    "throughput": 20.0,
                    "receivedKBytesPerSec": 102.4,
                    "sentKBytesPerSec": 12.8,
                },
            }
        )
        total, rows = jm.parse_statistics(fixture)
        self.assertIsNotNone(total)
        self.assertEqual(total["sampleCount"], 1200)
        self.assertEqual(total["pct2ResTime"], 120.5)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["transaction"], "GET /api/orders")

    def test_parse_summary_line(self):
        log = (
            "summary +     50 in 00:00:05 =   10.0/s Avg:    30 Min:     1 Max:   100 Err:     0 (0.00%)\n"
            "summary =   1200 in 00:01:00 =   20.0/s Avg:    45 Min:     2 Max:   900 Err:     3 (0.25%)\n"
        )
        parsed = jm.parse_summary_line(log)
        self.assertEqual(
            parsed,
            {
                "samples": 1200,
                "elapsed": "00:01:00",
                "tps": 20.0,
                "avg": 45,
                "min": 2,
                "max": 900,
                "err": 3,
                "errPct": "0.25%",
            },
        )

    def test_build_run_command_local_and_distributed(self):
        cfg = {
            "jmeterHome": "/opt/jmeter",
            "dataDir": "/tmp/orbit-jmeter-data",
            "clientRmiPort": 60000,
            "heapOpts": "-Xms1g -Xmx2g",
        }
        local_cmd = jm.build_run_command(
            cfg,
            "/home/ops/orbit-jmeter/runs/20261221-120000-abcd",
            "test.jmx",
            [("threads", "50"), ("note", "x; rm -rf /")],
            report=True,
        )
        self.assertIn("-Jthreads=50", local_cmd)
        self.assertIn("'-Jnote=x; rm -rf /'", local_cmd)
        self.assertIn("-e -o report", local_cmd)
        self.assertIn("< /dev/null", local_cmd)
        self.assertIn("-JdataDir=/tmp/orbit-jmeter-data/20261221-120000-abcd", local_cmd)
        self.assertNotIn(" -R ", local_cmd)

        dist_cmd = jm.build_run_command(
            cfg,
            "/home/ops/orbit-jmeter/runs/20261221-120000-abcd",
            "test.jmx",
            [("threads", "50")],
            report=True,
            remote_hosts=["10.0.0.2:1099", "10.0.0.3:1099"],
            master_rmi_host="10.0.0.1",
        )
        self.assertIn("-R 10.0.0.2:1099,10.0.0.3:1099", dist_cmd)
        self.assertIn("-Gthreads=50", dist_cmd)
        self.assertIn("-GdataDir=/tmp/orbit-jmeter-data/20261221-120000-abcd", dist_cmd)
        self.assertIn("-JdataDir=/tmp/orbit-jmeter-data/20261221-120000-abcd", dist_cmd)
        self.assertIn("-Jclient.rmi.localport=60000", dist_cmd)
        self.assertIn("-Jserver.rmi.ssl.disable=true", dist_cmd)
        self.assertIn("-Djava.rmi.server.hostname=10.0.0.1", dist_cmd)
        self.assertNotIn(" -X ", dist_cmd)
        self.assertNotIn(" --remoteexit", dist_cmd)

    def test_build_slave_start_command(self):
        cfg = {
            "jmeterHome": "/opt/jmeter",
            "rmiServerPort": 1099,
            "rmiLocalPort": 50000,
        }
        cmd = jm.build_slave_start_command(cfg, "/home/ops/orbit-jmeter/agent", "10.0.0.2")
        self.assertIn("/opt/jmeter/bin/jmeter", cmd)
        self.assertIn("-s -j jmeter-server.log", cmd)
        self.assertIn("-Djava.rmi.server.hostname=10.0.0.2", cmd)
        self.assertIn("-Jserver_port=1099", cmd)
        self.assertIn("-Jserver.rmi.localport=50000", cmd)
        self.assertIn("-Jserver.rmi.ssl.disable=true", cmd)
        self.assertIn("< /dev/null & echo $!", cmd)

    def test_workdir_shell_and_run_id(self):
        self.assertEqual(jm.workdir_shell({"workDir": "~/orbit-jmeter"}), '"$HOME"/orbit-jmeter')
        self.assertRegex(jm.new_run_id(), jm.RUN_ID_RE)


if __name__ == "__main__":
    unittest.main()
