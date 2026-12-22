import XCTest
@testable import AgentKit
@testable import Orbit

final class AgentExposureStoreTests: XCTestCase {
    func testDisabledServerIsNotExposedAndDefaultsToEnabled() {
        let suite = "AgentExposureStoreTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let store = AgentExposureStore(defaults: defaults)
        let server = AgentServerSummary(
            id: "id-a", name: "api", host: "h",
            port: 22, username: "u", folder: nil, tags: [], aiEnabled: true
        )
        XCTAssertTrue(store.isEnabled(serverId: "id-a"))
        store.setEnabled(false, serverId: "id-a")
        XCTAssertFalse(store.isEnabled(serverId: "id-a"))
        XCTAssertTrue(store.enabledServers(from: [server]).isEmpty)
    }

    func testBatchExposureUpdatesMultipleServersAtomically() {
        let suite = "AgentExposureStoreTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let store = AgentExposureStore(defaults: defaults)
        store.setEnabled(false, serverIds: ["a", "b"])
        XCTAssertFalse(store.isEnabled(serverId: "a"))
        XCTAssertFalse(store.isEnabled(serverId: "b"))
        XCTAssertTrue(store.isEnabled(serverId: "c"))
        store.setEnabled(true, serverIds: ["a"])
        XCTAssertTrue(store.isEnabled(serverId: "a"))
        XCTAssertFalse(store.isEnabled(serverId: "b"))
    }

    func testAgentServerExposureFilterByTagUntaggedAndQuery() {
        let makeServer = { (id: String, name: String) in
            Server(
                id: id,
                name: name,
                host: "10.0.0.1",
                port: 22,
                group_name: "",
                auth_type: "password",
                username: "root",
                password: "",
                private_key: "",
                key_source: "content",
                key_file_path: "",
                key_passphrase: "",
                credential_group_id: "",
                jump_server_id: "",
                folder_id: nil,
                is_pinned: false,
                pin_order: nil,
                last_connected_at: nil,
                last_attempted_at: nil,
                last_connection_result: nil,
                last_connection_error: nil,
                created_at: "2026-12-21T00:00:00Z",
                updated_at: "2026-12-21T00:00:00Z"
            )
        }
        let servers = [
            makeServer("s1", "test-web"),
            makeServer("s2", "prod-db"),
            makeServer("s3", "misc-node")
        ]
        let org = ServerOrganizationSnapshot(
            folders: [],
            tags: [
                ServerTag(id: "t-test", name: "测试主机", normalized_name: "测试主机", created_at: "", updated_at: ""),
                ServerTag(id: "t-prod", name: "生产主机", normalized_name: "生产主机", created_at: "", updated_at: "")
            ],
            tag_links: [
                ServerTagLink(server_id: "s1", tag_id: "t-test"),
                ServerTagLink(server_id: "s2", tag_id: "t-prod")
            ]
        )

        XCTAssertEqual(
            AgentServerExposureFilter.filter(servers: servers, organization: org, tagFilter: .all, query: "").map(\.id),
            ["s1", "s2", "s3"]
        )
        XCTAssertEqual(
            AgentServerExposureFilter.filter(servers: servers, organization: org, tagFilter: .untagged, query: "").map(\.id),
            ["s3"]
        )
        XCTAssertEqual(
            AgentServerExposureFilter.filter(servers: servers, organization: org, tagFilter: .tag("t-test"), query: "").map(\.id),
            ["s1"]
        )
        XCTAssertEqual(
            AgentServerExposureFilter.filter(servers: servers, organization: org, tagFilter: .all, query: "生产").map(\.id),
            ["s2"]
        )
    }

    func testAgentSettingsRouteHierarchy() {
        XCTAssertNil(AgentSettingsRoute.overview.parent)
        XCTAssertEqual(AgentSettingsRoute.servers.parent, .overview)
        XCTAssertEqual(AgentSettingsRoute.databases.parent, .overview)
        XCTAssertEqual(AgentSettingsRoute.plugins.parent, .overview)
        XCTAssertEqual(AgentSettingsRoute.activity.parent, .overview)
        XCTAssertEqual(AgentSettingsRoute.setup.parent, .overview)
        XCTAssertEqual(
            AgentSettingsRoute.pluginTarget(pluginId: "com.orbit.k8s", targetId: "cls-1").parent,
            .plugins
        )
        XCTAssertEqual(
            AgentSettingsRoute.pluginTarget(pluginId: "com.orbit.k8s", targetId: "cls-1").backLabel,
            "插件能力边界"
        )
        XCTAssertEqual(AgentSettingsRoute.servers.backLabel, "AI Agent")
    }

    func testAgentPluginPolicyUIFeatureGating() {
        XCTAssertFalse(AgentPluginPolicyUI.showsScopeRules(for: nil))
        XCTAssertFalse(AgentPluginPolicyUI.showsResourceDenylist(for: nil))

        let dockerSpec = PluginAIPolicySpec(
            targetLabel: "Docker 主机",
            scopeLabel: "Namespace",
            supportsTargets: true,
            supportsScopeAllowlist: false,
            supportsResourceDenylist: false,
            defaultAllowedScopes: [],
            defaultDeniedScopes: [],
            defaultDeniedReadResources: [],
            defaultDeniedWriteResources: [],
            defaultDisabledTools: []
        )
        XCTAssertFalse(AgentPluginPolicyUI.showsScopeRules(for: dockerSpec))
        XCTAssertFalse(AgentPluginPolicyUI.showsResourceDenylist(for: dockerSpec))

        let k8sSpec = PluginAIPolicySpec(
            targetLabel: "K8s 集群",
            scopeLabel: "Namespace",
            supportsTargets: true,
            supportsScopeAllowlist: true,
            supportsResourceDenylist: true,
            defaultAllowedScopes: ["default"],
            defaultDeniedScopes: ["kube-system"],
            defaultDeniedReadResources: ["secret"],
            defaultDeniedWriteResources: ["secret"],
            defaultDisabledTools: []
        )
        XCTAssertTrue(AgentPluginPolicyUI.showsScopeRules(for: k8sSpec))
        XCTAssertTrue(AgentPluginPolicyUI.showsResourceDenylist(for: k8sSpec))
    }
}
