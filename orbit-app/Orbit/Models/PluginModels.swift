import Foundation

enum JSONValue: Codable, Equatable {
    case string(String)
    case number(Double)
    case bool(Bool)
    case object([String: JSONValue])
    case array([JSONValue])
    case null

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let b = try? container.decode(Bool.self) {
            self = .bool(b)
        } else if let n = try? container.decode(Double.self) {
            self = .number(n)
        } else if let s = try? container.decode(String.self) {
            self = .string(s)
        } else if let arr = try? container.decode([JSONValue].self) {
            self = .array(arr)
        } else if let obj = try? container.decode([String: JSONValue].self) {
            self = .object(obj)
        } else {
            self = .null
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .string(let s): try container.encode(s)
        case .number(let n): try container.encode(n)
        case .bool(let b): try container.encode(b)
        case .object(let o): try container.encode(o)
        case .array(let a): try container.encode(a)
        case .null: try container.encodeNil()
        }
    }

    var stringValue: String {
        switch self {
        case .string(let s): return s
        case .number(let n):
            return n.truncatingRemainder(dividingBy: 1) == 0 ? String(Int(n)) : String(n)
        case .bool(let b): return b ? "true" : "false"
        case .null: return ""
        default: return ""
        }
    }

    var boolValue: Bool {
        switch self {
        case .bool(let b): return b
        case .string(let s): return s.lowercased() == "true" || s == "1"
        case .number(let n): return n != 0
        default: return false
        }
    }

    var objectValue: [String: JSONValue] {
        if case .object(let o) = self { return o }
        return [:]
    }

    var anyValue: Any {
        switch self {
        case .string(let s): return s
        case .number(let n): return n.truncatingRemainder(dividingBy: 1) == 0 ? Int(n) : n
        case .bool(let b): return b
        case .array(let arr): return arr.map(\.anyValue)
        case .object(let obj): return obj.mapValues(\.anyValue)
        case .null: return NSNull()
        }
    }
}

struct PluginCatalogResponse: Codable, Equatable {
    let pluginsDir: String
    let installed: [InstalledPluginView]
}

struct InstalledPluginView: Codable, Identifiable, Equatable {
    let id: String
    let manifest: PluginManifest
    let path: String
    let enabled: Bool
    let pinned: Bool
    let pinOrder: Int64
    let config: JSONValue
    let configuredSecrets: [String]
    let loadError: String?
}

struct PluginManifest: Codable, Equatable {
    let apiVersion: String
    let id: String
    let name: String
    let version: String
    let minOrbitVersion: String?
    let author: String
    let description: String
    let homepage: String?
    let runtime: PluginRuntimeSpec
    let configSchema: [PluginConfigField]
    let secrets: [PluginSecretField]
    let permissions: [String]
    let contributes: PluginContributes
}

struct PluginRuntimeSpec: Codable, Equatable {
    let type: String
    let command: String?
    let args: [String]
    let timeoutMs: UInt64
    let lifecycle: String?
}

struct PluginConfigOption: Codable, Equatable, Hashable {
    let label: String
    let value: String
}

struct PluginConfigField: Codable, Identifiable, Equatable {
    let key: String
    let label: String
    let type: String
    let `default`: JSONValue?
    let placeholder: String?
    let options: [PluginConfigOption]
    let required: Bool

    var id: String { key }
}

struct PluginSecretField: Codable, Identifiable, Equatable {
    let key: String
    let label: String
    let placeholder: String?
    let required: Bool

    var id: String { key }
}

struct PluginContributes: Codable, Equatable {
    let inventoryProvider: PluginInventoryProvider?
    let panels: [PluginPanelContribution]
    let commands: [PluginCommandContribution]
    let sftpActions: [PluginSftpActionContribution]
    let aiPolicy: PluginAIPolicySpec?
    let aiTools: [PluginAIToolContribution]
    let highlights: [PluginHighlightRule]
    let snippets: [PluginSnippetItem]
}

struct PluginAIPolicySpec: Codable, Equatable {
    let targetLabel: String
    let scopeLabel: String
    let supportsTargets: Bool
    let supportsScopeAllowlist: Bool
    let supportsResourceDenylist: Bool
    let defaultAllowedScopes: [String]
    let defaultDeniedScopes: [String]
    let defaultDeniedReadResources: [String]
    let defaultDeniedWriteResources: [String]
    let defaultDisabledTools: [String]
}

struct PluginInventoryProvider: Codable, Equatable {
    let id: String
    let title: String
    let icon: String
    let syncIntervalSec: UInt64
}

struct PluginPanelContribution: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let icon: String
    let location: String
    let scope: String
    let renderer: String?
    let entry: String?

    var isWorkspaceTab: Bool { location == "workspace_tab" }
    var isWebView: Bool { renderer == "webview" }
}

struct PluginCommandContribution: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let keywords: [String]
    let risk: String
}

struct PluginSftpActionContribution: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let target: String
}

struct PluginAIToolContribution: Codable, Identifiable, Equatable {
    let id: String
    let mcpName: String?
    let title: String?
    let description: String
    let mode: String
    let defaultEnabled: Bool?
}

struct PluginAgentTarget: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let mode: String?
    let subtitle: String?
    let serverId: String?
    let knownScopes: [String]
}

struct EffectivePluginPolicy: Codable, Equatable {
    let pluginId: String
    let targetId: String
    let enabled: Bool
    let accessMode: String
    let allowedScopes: [String]
    let deniedScopes: [String]
    let disabledTools: [String]
    let enabledTools: [String]
    let deniedReadResources: [String]
    let deniedWriteResources: [String]
    let effectiveEnabledTools: [String]
    let updatedAt: String
}

struct PluginAgentToolSummary: Codable, Identifiable, Equatable {
    let id: String
    let mcpName: String
    let title: String
    let description: String
    let mode: String
    let defaultEnabled: Bool
    let isListTargets: Bool
}

struct PluginAgentTargetOverview: Codable, Identifiable, Equatable {
    let target: PluginAgentTarget
    let policy: EffectivePluginPolicy

    var id: String { target.id }
}

struct PluginAgentOverviewItem: Codable, Identifiable, Equatable {
    let pluginId: String
    let pluginName: String
    let enabled: Bool
    let aiPolicy: PluginAIPolicySpec?
    let tools: [PluginAgentToolSummary]
    let targets: [PluginAgentTargetOverview]
    let targetError: String?

    var id: String { pluginId }
}

struct PluginAgentOverviewResponse: Codable, Equatable {
    let plugins: [PluginAgentOverviewItem]
}

struct PluginAgentMcpToolsResponse: Codable, Equatable {
    struct ToolItem: Codable, Equatable {
        let name: String
        let description: String
        let inputSchema: JSONValue
    }
    let tools: [ToolItem]
}

struct PluginAgentEvaluationDetail: Codable, Equatable {
    let pluginId: String
    let toolId: String
    let mcpName: String
    let mode: String
    let approval: String
    let grantKey: String
    let fingerprint: String
    let targetId: String
    let targetName: String
    let summary: String
}

struct PluginAgentEvaluationResponse: Codable, Equatable {
    let matched: Bool
    let allowed: Bool?
    let code: String?
    let message: String?
    let evaluation: PluginAgentEvaluationDetail?
}

struct PluginAgentExposureStatus: Codable, Equatable {
    let exposed: Bool
    let allowWrite: Bool
}

struct PluginAgentExecutionResponse: Codable, Equatable {
    let result: JSONValue
    let redactionCount: Int?
    let targetId: String?
    let targetName: String?
    let mode: String?
    let summary: String?
}

struct PluginHighlightRule: Codable, Identifiable, Equatable {
    let id: String
    let pattern: String
    let colorHex: String
}

struct PluginSnippetItem: Codable, Equatable {
    let name: String
    let command: String
    let description: String
    let tags: [String]
}

struct PluginToast: Codable, Equatable {
    let level: String
    let message: String
}

struct PluginRpcOutcome: Codable {
    let result: JSONValue
    let toasts: [PluginToast]
}

struct PluginInventorySyncSummary: Codable, Equatable {
    let pluginId: String
    let created: Int
    let updated: Int
    let total: Int
}

struct ActivePluginPanel: Equatable, Hashable, Identifiable {
    let pluginId: String
    let panelId: String
    let title: String
    let icon: String

    var id: String { "\(pluginId)::\(panelId)" }
}

struct PluginConfirmSpec: Codable, Equatable {
    let title: String
    let message: String
}

struct PluginActionSpec: Codable, Identifiable, Equatable {
    let id: String
    let label: String
    let style: String?
    let payload: [String: JSONValue]?
    let confirm: PluginConfirmSpec?
}

struct PluginStatItem: Codable, Equatable {
    let label: String
    let value: String
    let tone: String?
}

struct PluginTableColumn: Codable, Identifiable, Equatable {
    let key: String
    let title: String

    var id: String { key }
}

struct PluginTableRow: Codable, Identifiable, Equatable {
    let id: String
    let cells: [String: String]
    let rowActions: [PluginActionSpec]?
    let selectable: Bool?
}

struct PluginKeyValueItem: Codable, Equatable {
    let key: String
    let value: String
    let mono: Bool?
}

struct PluginFormField: Codable, Identifiable, Equatable {
    let key: String
    let label: String
    let type: String?
    let `default`: JSONValue?
    let placeholder: String?
    let options: [PluginConfigOption]?
    let multiple: Bool?
    let extensions: [String]?

    var id: String { key }
}

struct PluginUIBlock: Codable, Equatable {
    let type: String
    let title: String?
    let message: String?
    let content: String?
    let language: String?
    let code: String?
    let searchable: Bool?
    let items: [PluginStatItem]?
    let kvItems: [PluginKeyValueItem]?
    let actions: [PluginActionSpec]?
    let action: PluginActionSpec?
    let columns: [PluginTableColumn]?
    let rows: [PluginTableRow]?
    let bulkActions: [PluginActionSpec]?
    let fields: [PluginFormField]?
    let submitAction: String?
    let submitLabel: String?

    enum CodingKeys: String, CodingKey {
        case type, title, message, content, language, code, searchable
        case items, actions, action, columns, rows, bulkActions, fields, submitAction, submitLabel
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        type = try c.decode(String.self, forKey: .type)
        title = try c.decodeIfPresent(String.self, forKey: .title)
        message = try c.decodeIfPresent(String.self, forKey: .message)
        content = try c.decodeIfPresent(String.self, forKey: .content)
        language = try c.decodeIfPresent(String.self, forKey: .language)
        code = try c.decodeIfPresent(String.self, forKey: .code)
        searchable = try c.decodeIfPresent(Bool.self, forKey: .searchable)
        actions = try c.decodeIfPresent([PluginActionSpec].self, forKey: .actions)
        action = try c.decodeIfPresent(PluginActionSpec.self, forKey: .action)
        columns = try c.decodeIfPresent([PluginTableColumn].self, forKey: .columns)
        rows = try c.decodeIfPresent([PluginTableRow].self, forKey: .rows)
        bulkActions = try c.decodeIfPresent([PluginActionSpec].self, forKey: .bulkActions)
        fields = try c.decodeIfPresent([PluginFormField].self, forKey: .fields)
        submitAction = try c.decodeIfPresent(String.self, forKey: .submitAction)
        submitLabel = try c.decodeIfPresent(String.self, forKey: .submitLabel)
        if type == "key_value" {
            kvItems = try c.decodeIfPresent([PluginKeyValueItem].self, forKey: .items)
            items = nil
        } else {
            items = try c.decodeIfPresent([PluginStatItem].self, forKey: .items)
            kvItems = nil
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(type, forKey: .type)
        try c.encodeIfPresent(title, forKey: .title)
        try c.encodeIfPresent(message, forKey: .message)
        try c.encodeIfPresent(content, forKey: .content)
        try c.encodeIfPresent(language, forKey: .language)
        try c.encodeIfPresent(code, forKey: .code)
        try c.encodeIfPresent(searchable, forKey: .searchable)
        try c.encodeIfPresent(actions, forKey: .actions)
        try c.encodeIfPresent(action, forKey: .action)
        try c.encodeIfPresent(columns, forKey: .columns)
        try c.encodeIfPresent(rows, forKey: .rows)
        try c.encodeIfPresent(bulkActions, forKey: .bulkActions)
        try c.encodeIfPresent(fields, forKey: .fields)
        try c.encodeIfPresent(submitAction, forKey: .submitAction)
        try c.encodeIfPresent(submitLabel, forKey: .submitLabel)
        if type == "key_value" {
            try c.encodeIfPresent(kvItems, forKey: .items)
        } else {
            try c.encodeIfPresent(items, forKey: .items)
        }
    }
}

struct PluginPanelDocument: Codable, Equatable {
    let title: String
    let subtitle: String?
    let refreshAction: String?
    let autoRefreshSec: Int?
    let blocks: [PluginUIBlock]
}

struct PluginActionResponse: Codable {
    let toast: PluginToast?
    let panel: PluginPanelDocument?
    let insertCommand: String?
    let openPath: String?
}

struct PluginRegistrySource: Codable, Identifiable, Equatable {
    let name: String
    let url: String
    let builtin: Bool

    var id: String { url }
}

struct OnlinePluginItem: Codable, Identifiable, Equatable {
    let id: String
    let name: String
    let version: String
    let minOrbitVersion: String?
    let author: String
    let category: String
    let runtimeType: String
    let description: String
    let icon: String
    let homepage: String?
    let permissions: [String]
    let downloadUrl: String
    let sha256: String?
    let size: UInt64
    let official: Bool
    let sourceName: String
    let sourceUrl: String
    let installed: Bool
    let installedVersion: String?
    let updateAvailable: Bool
}

struct PluginRegistryResponse: Codable, Equatable {
    let sources: [PluginRegistrySource]
    let plugins: [OnlinePluginItem]
    let errors: [String]
    let fetchedAt: String
}
