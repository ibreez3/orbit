import Foundation
import SwiftUI
import AppKit

struct Server: Codable, Identifiable {
    let id: String
    let name: String
    let host: String
    let port: UInt16
    let group_name: String
    let auth_type: String
    let username: String
    let password: String
    let private_key: String
    let key_source: String
    let key_file_path: String
    let key_passphrase: String
    let credential_group_id: String
    let jump_server_id: String
    let proxy_type: String
    let proxy_host: String
    let proxy_port: UInt16
    let proxy_username: String
    let proxy_password: String
    let folder_id: String?
    let is_pinned: Bool
    let pin_order: Int64?
    let last_connected_at: String?
    let last_attempted_at: String?
    let last_connection_result: String?
    let last_connection_error: String?
    let created_at: String
    let updated_at: String

    var displayName: String { name }
    var isJumpConfigured: Bool { !jump_server_id.isEmpty }
    var isProxyConfigured: Bool { !proxy_type.isEmpty && !proxy_host.isEmpty && proxy_port > 0 }

    init(
        id: String,
        name: String,
        host: String,
        port: UInt16,
        group_name: String,
        auth_type: String,
        username: String,
        password: String,
        private_key: String,
        key_source: String,
        key_file_path: String,
        key_passphrase: String,
        credential_group_id: String,
        jump_server_id: String,
        proxy_type: String = "",
        proxy_host: String = "",
        proxy_port: UInt16 = 0,
        proxy_username: String = "",
        proxy_password: String = "",
        folder_id: String?,
        is_pinned: Bool,
        pin_order: Int64?,
        last_connected_at: String?,
        last_attempted_at: String?,
        last_connection_result: String?,
        last_connection_error: String?,
        created_at: String,
        updated_at: String
    ) {
        self.id = id
        self.name = name
        self.host = host
        self.port = port
        self.group_name = group_name
        self.auth_type = auth_type
        self.username = username
        self.password = password
        self.private_key = private_key
        self.key_source = key_source
        self.key_file_path = key_file_path
        self.key_passphrase = key_passphrase
        self.credential_group_id = credential_group_id
        self.jump_server_id = jump_server_id
        self.proxy_type = proxy_type
        self.proxy_host = proxy_host
        self.proxy_port = proxy_port
        self.proxy_username = proxy_username
        self.proxy_password = proxy_password
        self.folder_id = folder_id
        self.is_pinned = is_pinned
        self.pin_order = pin_order
        self.last_connected_at = last_connected_at
        self.last_attempted_at = last_attempted_at
        self.last_connection_result = last_connection_result
        self.last_connection_error = last_connection_error
        self.created_at = created_at
        self.updated_at = updated_at
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        host = try c.decode(String.self, forKey: .host)
        port = try c.decode(UInt16.self, forKey: .port)
        group_name = try c.decodeIfPresent(String.self, forKey: .group_name) ?? ""
        auth_type = try c.decodeIfPresent(String.self, forKey: .auth_type) ?? "password"
        username = try c.decode(String.self, forKey: .username)
        password = try c.decodeIfPresent(String.self, forKey: .password) ?? ""
        private_key = try c.decodeIfPresent(String.self, forKey: .private_key) ?? ""
        key_source = try c.decodeIfPresent(String.self, forKey: .key_source) ?? "content"
        key_file_path = try c.decodeIfPresent(String.self, forKey: .key_file_path) ?? ""
        key_passphrase = try c.decodeIfPresent(String.self, forKey: .key_passphrase) ?? ""
        credential_group_id = try c.decodeIfPresent(String.self, forKey: .credential_group_id) ?? ""
        jump_server_id = try c.decodeIfPresent(String.self, forKey: .jump_server_id) ?? ""
        proxy_type = try c.decodeIfPresent(String.self, forKey: .proxy_type) ?? ""
        proxy_host = try c.decodeIfPresent(String.self, forKey: .proxy_host) ?? ""
        proxy_port = try c.decodeIfPresent(UInt16.self, forKey: .proxy_port) ?? 0
        proxy_username = try c.decodeIfPresent(String.self, forKey: .proxy_username) ?? ""
        proxy_password = try c.decodeIfPresent(String.self, forKey: .proxy_password) ?? ""
        folder_id = try c.decodeIfPresent(String.self, forKey: .folder_id)
        is_pinned = try c.decodeIfPresent(Bool.self, forKey: .is_pinned) ?? false
        pin_order = try c.decodeIfPresent(Int64.self, forKey: .pin_order)
        last_connected_at = try c.decodeIfPresent(String.self, forKey: .last_connected_at)
        last_attempted_at = try c.decodeIfPresent(String.self, forKey: .last_attempted_at)
        last_connection_result = try c.decodeIfPresent(String.self, forKey: .last_connection_result)
        last_connection_error = try c.decodeIfPresent(String.self, forKey: .last_connection_error)
        created_at = try c.decodeIfPresent(String.self, forKey: .created_at) ?? ""
        updated_at = try c.decodeIfPresent(String.self, forKey: .updated_at) ?? ""
    }
}

struct ServerInput: Codable {
    var name: String
    var host: String
    var port: UInt16?
    var group_name: String?
    var auth_type: String?
    var username: String
    var password: String?
    var private_key: String?
    var key_source: String?
    var key_file_path: String?
    var key_passphrase: String?
    var credential_group_id: String?
    var jump_server_id: String?
    var proxy_type: String? = nil
    var proxy_host: String? = nil
    var proxy_port: UInt16? = nil
    var proxy_username: String? = nil
    var proxy_password: String? = nil
    var folder_id: String? = nil
}

struct CredentialGroup: Codable, Identifiable {
    let id: String
    let name: String
    let auth_type: String
    let username: String
    let password: String
    let private_key: String
    let key_source: String
    let key_file_path: String
    let key_passphrase: String
    let created_at: String
    let updated_at: String
}

struct CredentialGroupInput: Codable {
    var name: String
    var auth_type: String?
    var username: String
    var password: String?
    var private_key: String?
    var key_source: String?
    var key_file_path: String?
    var key_passphrase: String?
}

struct DiskMountInfo: Codable, Identifiable, Equatable {
    let filesystem: String
    let mount_point: String
    let total: String
    let used: String
    let available: String
    let percent: Double

    var id: String { "\(filesystem):\(mount_point)" }
}

struct ListeningPortInfo: Codable, Identifiable, Equatable {
    let proto: String
    let local_address: String
    let port: String
    let state: String
    let pid: UInt32?
    let process_name: String

    var id: String { "\(proto)-\(local_address)-\(port)-\(pid ?? 0)-\(process_name)" }
}

struct ServerStats: Codable {
    let cpu_usage: Double
    let mem_total_mb: UInt64
    let mem_used_mb: UInt64
    let mem_percent: Double
    let disk_total: String
    let disk_used: String
    let disk_percent: Double
    let net_rx_kbps: Double?
    let net_tx_kbps: Double?
    let net_rx_bytes: UInt64?
    let net_tx_bytes: UInt64?
    let net_interface: String?
    let uptime: String
    let load_avg: String
    let disks: [DiskMountInfo]
    let disk_read_bytes: UInt64?
    let disk_write_bytes: UInt64?
    let os_name: String
    let kernel: String
    let cpu_model: String
    let cpu_cores: UInt32
    let hostname: String
    let ip_addresses: String
    let tcp_established: UInt32
    let tcp_listen: UInt32

    init(
        cpu_usage: Double,
        mem_total_mb: UInt64,
        mem_used_mb: UInt64,
        mem_percent: Double,
        disk_total: String,
        disk_used: String,
        disk_percent: Double,
        net_rx_kbps: Double?,
        net_tx_kbps: Double?,
        net_rx_bytes: UInt64?,
        net_tx_bytes: UInt64?,
        net_interface: String?,
        uptime: String,
        load_avg: String,
        disks: [DiskMountInfo] = [],
        disk_read_bytes: UInt64? = nil,
        disk_write_bytes: UInt64? = nil,
        os_name: String = "",
        kernel: String = "",
        cpu_model: String = "",
        cpu_cores: UInt32 = 0,
        hostname: String = "",
        ip_addresses: String = "",
        tcp_established: UInt32 = 0,
        tcp_listen: UInt32 = 0
    ) {
        self.cpu_usage = cpu_usage
        self.mem_total_mb = mem_total_mb
        self.mem_used_mb = mem_used_mb
        self.mem_percent = mem_percent
        self.disk_total = disk_total
        self.disk_used = disk_used
        self.disk_percent = disk_percent
        self.net_rx_kbps = net_rx_kbps
        self.net_tx_kbps = net_tx_kbps
        self.net_rx_bytes = net_rx_bytes
        self.net_tx_bytes = net_tx_bytes
        self.net_interface = net_interface
        self.uptime = uptime
        self.load_avg = load_avg
        self.disks = disks
        self.disk_read_bytes = disk_read_bytes
        self.disk_write_bytes = disk_write_bytes
        self.os_name = os_name
        self.kernel = kernel
        self.cpu_model = cpu_model
        self.cpu_cores = cpu_cores
        self.hostname = hostname
        self.ip_addresses = ip_addresses
        self.tcp_established = tcp_established
        self.tcp_listen = tcp_listen
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        cpu_usage = try c.decode(Double.self, forKey: .cpu_usage)
        mem_total_mb = try c.decode(UInt64.self, forKey: .mem_total_mb)
        mem_used_mb = try c.decode(UInt64.self, forKey: .mem_used_mb)
        mem_percent = try c.decode(Double.self, forKey: .mem_percent)
        disk_total = try c.decode(String.self, forKey: .disk_total)
        disk_used = try c.decode(String.self, forKey: .disk_used)
        disk_percent = try c.decode(Double.self, forKey: .disk_percent)
        net_rx_kbps = try c.decodeIfPresent(Double.self, forKey: .net_rx_kbps)
        net_tx_kbps = try c.decodeIfPresent(Double.self, forKey: .net_tx_kbps)
        net_rx_bytes = try c.decodeIfPresent(UInt64.self, forKey: .net_rx_bytes)
        net_tx_bytes = try c.decodeIfPresent(UInt64.self, forKey: .net_tx_bytes)
        net_interface = try c.decodeIfPresent(String.self, forKey: .net_interface)
        uptime = try c.decodeIfPresent(String.self, forKey: .uptime) ?? ""
        load_avg = try c.decodeIfPresent(String.self, forKey: .load_avg) ?? ""
        disks = try c.decodeIfPresent([DiskMountInfo].self, forKey: .disks) ?? []
        disk_read_bytes = try c.decodeIfPresent(UInt64.self, forKey: .disk_read_bytes)
        disk_write_bytes = try c.decodeIfPresent(UInt64.self, forKey: .disk_write_bytes)
        os_name = try c.decodeIfPresent(String.self, forKey: .os_name) ?? ""
        kernel = try c.decodeIfPresent(String.self, forKey: .kernel) ?? ""
        cpu_model = try c.decodeIfPresent(String.self, forKey: .cpu_model) ?? ""
        cpu_cores = try c.decodeIfPresent(UInt32.self, forKey: .cpu_cores) ?? 0
        hostname = try c.decodeIfPresent(String.self, forKey: .hostname) ?? ""
        ip_addresses = try c.decodeIfPresent(String.self, forKey: .ip_addresses) ?? ""
        tcp_established = try c.decodeIfPresent(UInt32.self, forKey: .tcp_established) ?? 0
        tcp_listen = try c.decodeIfPresent(UInt32.self, forKey: .tcp_listen) ?? 0
    }
}

struct FileEntry: Codable, Identifiable {
    var name: String
    var path: String
    let is_dir: Bool
    var size: UInt64
    var modified: String
    var permissions: String

    var id: String { path }
}

enum TabType: String, CaseIterable {
    case terminal
    case sftp
    case monitor
    case database
    case plugin
}

// MARK: - Database

struct DatabaseConnection: Codable, Identifiable {
    let id: String
    let name: String
    let group_name: String
    let engine: String
    let ssh_server_id: String
    let use_ssh_tunnel: Bool
    let host: String
    let port: UInt16
    let database_name: String
    let username: String
    let password: String
    let sqlite_path: String
    let ssl_mode: String
    let created_at: String
    let updated_at: String
}

struct DatabaseConnectionInput: Codable {
    var name: String
    var group_name: String?
    var engine: String
    var ssh_server_id: String?
    var use_ssh_tunnel: Bool?
    var host: String?
    var port: UInt16?
    var database_name: String?
    var username: String?
    var password: String?
    var sqlite_path: String?
    var ssl_mode: String?
}

struct DatabaseSchema: Codable {
    let connection_id: String
    let engine: String
    let tables: [DatabaseTableSchema]
}

struct DatabaseTableSchema: Codable, Identifiable {
    var namespace: String? = nil
    let name: String
    let columns: [DatabaseColumnSchema]

    var id: String {
        guard let namespace else { return name }
        return Self.qualified(namespace, name)
    }

    var displayName: String { namespace.map { $0 + "." + name } ?? name }

    static func qualified(_ namespace: String, _ name: String) -> String {
        [namespace, name].map { DatabaseQueryPolicy.quoteIdentifier($0, engine: "postgres") }.joined(separator: ".")
    }
}

struct DatabaseColumnSchema: Codable, Identifiable {
    let name: String
    let db_type: String
    let nullable: Bool
    let primary_key: Bool
    let default_value: String?
    let auto_generated: Bool?

    var id: String { name }
}

struct DatabaseQueryRequest: Codable {
    var sql: String
    var read_only: Bool
    var timeout_ms: UInt32
    var single_row_write: Bool? = nil
}

struct DatabaseQueryResult: Codable {
    let columns: [String]
    let rows: [[String?]]
    let affected_rows: UInt64
    let elapsed_ms: UInt64
    let message: String
}

struct DatabaseBackupRecord: Codable, Identifiable {
    let id: String
    let connection_id: String
    let connection_name: String
    let engine: String
    let artifact_path: String
    let operation: String
    let status: String
    let summary: String
    let created_at: String
}

struct DatabaseOperationResult: Codable {
    let ok: Bool
    let code: String
    let message: String
    let artifact_path: String?
    let affected_rows: UInt64?
}

struct DatabaseRestoreRequest: Codable {
    var backup_path: String
    var target_connection_id: String
    var mode: String
}

struct DatabaseImportPlan: Codable {
    var backup_path: String
    var target_connection_id: String
    var mode: String
    var tables: [DatabaseImportTablePlan]
}

struct DatabaseImportTablePlan: Codable, Identifiable {
    var source_table: String
    var target_table: String
    var columns: [DatabaseImportColumnMapping]

    var id: String { source_table }
}

struct DatabaseImportColumnMapping: Codable, Identifiable {
    var source_column: String
    var target_column: String?
    var target_type: String
    var required_without_default: Bool

    var id: String { source_column }
}

struct DatabaseImportRequest: Codable {
    var plan: DatabaseImportPlan
}

struct DatabasePanelSnapshot {
    var databaseName: String = ""
    var schema: DatabaseSchema?
    var selectedTable: String?
    var sqlText: String = ""
    var queryResult: DatabaseQueryResult?
    var error: String?
    var lastUpdated: Date?
}

struct AppTheme: RawRepresentable, Hashable, Identifiable, CaseIterable {
    let rawValue: String

    var id: String { rawValue }

    init?(rawValue: String) {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        self.rawValue = Self.canonicalID(for: trimmed)
    }

    private init(canonical: String) {
        self.rawValue = canonical
    }

    static let light = AppTheme(canonical: "light")
    static let dark = AppTheme(canonical: "dark")
    static let catppuccinLatte = AppTheme(canonical: "catppuccinLatte")
    static let catppuccinFrappe = AppTheme(canonical: "catppuccinFrappe")
    static let catppuccinMacchiato = AppTheme(canonical: "catppuccinMacchiato")
    static let catppuccinMocha = AppTheme(canonical: "catppuccinMocha")
    static let dracula = AppTheme(canonical: "dracula")
    static let tokyoNight = AppTheme(canonical: "tokyoNight")
    static let nord = AppTheme(canonical: "nord")
    static let solarizedDark = AppTheme(canonical: "solarizedDark")
    static let gruvboxDark = AppTheme(canonical: "gruvboxDark")

    static let allCases: [AppTheme] = [
        .light,
        .dark,
        .catppuccinLatte,
        .catppuccinFrappe,
        .catppuccinMacchiato,
        .catppuccinMocha,
        .dracula,
        .tokyoNight,
        .nord,
        .solarizedDark,
        .gruvboxDark,
    ]

    /// Maps a theme file identifier such as `catppuccin-mocha` onto the
    /// canonical built-in identifier. Custom theme files remain addressable by
    /// their own file identifier.
    init?(themeFileID id: String) {
        let trimmed = id.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if let builtIn = Self.allCases.first(where: {
            Self.normalizedID($0.rawValue) == Self.normalizedID(trimmed)
        }) {
            self = builtIn
            return
        }
        guard ThemeManager.shared.theme(withId: trimmed) != nil else { return nil }
        self.init(rawValue: trimmed)
    }

    private static func canonicalID(for id: String) -> String {
        allCases.first(where: {
            normalizedID($0.rawValue) == normalizedID(id)
        })?.rawValue ?? id
    }

    private static func normalizedID(_ id: String) -> String {
        id.lowercased()
            .replacingOccurrences(of: "-", with: "")
            .replacingOccurrences(of: "_", with: "")
    }
}

struct ThemeColors {
    let background: (red: CGFloat, green: CGFloat, blue: CGFloat)
    let foreground: (red: CGFloat, green: CGFloat, blue: CGFloat)
    let windowBg: (red: CGFloat, green: CGFloat, blue: CGFloat)
    let cursor: (red: CGFloat, green: CGFloat, blue: CGFloat)
    let ansi: [(red: UInt16, green: UInt16, blue: UInt16)]

    static func colors(for theme: AppTheme) -> ThemeColors {
        // Try loading from ThemeManager (supports file-based themes)
        if let orbitTheme = ThemeManager.shared.theme(withId: theme.rawValue) {
            return orbitTheme.colors
        }
        // Fallback: match built-in themes
        let builtIn = OrbitTheme.allBuiltIn
        if let match = builtIn.first(where: { $0.id == theme.rawValue }) {
            return match.colors
        }
        return OrbitTheme.builtInCatppuccinMocha.colors
    }
}

enum SpotlightSection: String, CaseIterable {
    case servers
    case databases
    case credentials
    case actions
}

struct TabItem: Identifiable {
    let id: String
    let type: TabType
    var serverId: String?
    var connectionTarget: ServerConnectionTarget
    var serverName: String
    var title: String
    var sessionId: String?
    var paneTree: PaneNode?
    var paneTargets: [String: ServerConnectionTarget]
    var paneTitles: [String: String]
    var focusedChannelId: String?
    var initialCommand: String?
    var sessionGeneration: Int
    var pluginId: String?
    var pluginPanelId: String?
    var pluginIcon: String?

    init(
        id: String,
        type: TabType,
        serverId: String?,
        connectionTarget: ServerConnectionTarget? = nil,
        serverName: String,
        title: String,
        sessionId: String? = nil,
        paneTree: PaneNode? = nil,
        paneTargets: [String: ServerConnectionTarget] = [:],
        paneTitles: [String: String] = [:],
        focusedChannelId: String? = nil,
        initialCommand: String? = nil,
        sessionGeneration: Int = 0,
        pluginId: String? = nil,
        pluginPanelId: String? = nil,
        pluginIcon: String? = nil
    ) {
        self.id = id
        self.type = type
        self.serverName = serverName
        self.title = title
        self.sessionId = sessionId
        self.paneTree = paneTree
        self.paneTargets = paneTargets
        self.paneTitles = paneTitles
        self.focusedChannelId = focusedChannelId
        self.initialCommand = initialCommand
        self.sessionGeneration = sessionGeneration
        self.pluginId = pluginId
        self.pluginPanelId = pluginPanelId
        self.pluginIcon = pluginIcon

        if let connectionTarget {
            self.connectionTarget = connectionTarget
            switch connectionTarget {
            case .saved(let serverId):
                self.serverId = serverId
            case .temporary, .local:
                self.serverId = nil
            }
        } else if serverId == "local" {
            self.serverId = nil
            self.connectionTarget = .local
        } else if let serverId {
            self.serverId = serverId
            self.connectionTarget = .saved(serverId: serverId)
        } else {
            self.serverId = nil
            self.connectionTarget = .temporary(tabId: id)
        }
    }

    func connectionTarget(for channelId: String) -> ServerConnectionTarget {
        paneTargets[channelId] ?? connectionTarget
    }

    func displayTitle(for channelId: String) -> String {
        paneTitles[channelId] ?? serverName
    }

    func isLocalChannel(_ channelId: String) -> Bool {
        if case .local = connectionTarget(for: channelId) {
            return true
        }
        return false
    }
}

enum SplitDirection: String, Codable {
    case horizontal
    case vertical
}

enum PaneNavigationDirection {
    case left
    case right
    case up
    case down
}

indirect enum PaneNode: Identifiable {
    case leaf(channelId: String)
    case split(id: String, direction: SplitDirection, ratio: Double, first: PaneNode, second: PaneNode)

    var firstChannelId: String {
        switch self {
        case .leaf(let channelId):
            return channelId
        case .split(_, _, _, let first, _):
            return first.firstChannelId
        }
    }

    /// Returns the pane adjacent to `channelId` in the given screen direction.
    func neighbor(of channelId: String, direction: PaneNavigationDirection) -> String? {
        var branches: [(split: PaneNode, wentFirst: Bool)] = []

        func collectPath(_ node: PaneNode) -> Bool {
            switch node {
            case .leaf(let id):
                return id == channelId
            case .split(_, _, _, let first, let second):
                if collectPath(first) {
                    branches.append((node, true))
                    return true
                }
                if collectPath(second) {
                    branches.append((node, false))
                    return true
                }
                return false
            }
        }

        guard collectPath(self) else { return nil }

        let axis: SplitDirection
        let movingTowardSecond: Bool
        switch direction {
        case .left:
            axis = .horizontal
            movingTowardSecond = false
        case .right:
            axis = .horizontal
            movingTowardSecond = true
        case .up:
            axis = .vertical
            movingTowardSecond = false
        case .down:
            axis = .vertical
            movingTowardSecond = true
        }

        for branch in branches {
            guard case .split(_, let splitDirection, _, let first, let second) = branch.split,
                  splitDirection == axis else {
                continue
            }
            if movingTowardSecond, branch.wentFirst {
                return second.firstChannelId
            }
            if !movingTowardSecond, !branch.wentFirst {
                return first.firstChannelId
            }
        }
        return nil
    }

    var id: String {
        switch self {
        case .leaf(let channelId):
            return channelId
        case .split(let id, _, _, _, _):
            return id
        }
    }

    var channelIds: [String] {
        switch self {
        case .leaf(let channelId):
            return [channelId]
        case .split(_, _, _, let first, let second):
            return first.channelIds + second.channelIds
        }
    }

    func contains(_ channelId: String) -> Bool {
        channelIds.contains(channelId)
    }

    func findAdjacent(channelId: String, forward: Bool) -> String? {
        let ids = channelIds
        guard let idx = ids.firstIndex(of: channelId) else { return nil }
        let next = forward ? idx + 1 : idx - 1
        guard next >= 0, next < ids.count else { return nil }
        return ids[next]
    }

    func replacingLeaf(channelId: String, with node: PaneNode) -> PaneNode {
        switch self {
        case .leaf(let cid):
            return cid == channelId ? node : self
        case .split(let sid, let dir, let ratio, let first, let second):
            return .split(id: sid, direction: dir, ratio: ratio,
                          first: first.replacingLeaf(channelId: channelId, with: node),
                          second: second.replacingLeaf(channelId: channelId, with: node))
        }
    }

    func updateRatio(splitId: String, newRatio: Double) -> PaneNode {
        switch self {
        case .leaf:
            return self
        case .split(let sid, let dir, let ratio, let first, let second):
            if sid == splitId {
                return .split(id: sid, direction: dir, ratio: newRatio, first: first, second: second)
            }
            return .split(id: sid, direction: dir, ratio: ratio,
                          first: first.updateRatio(splitId: splitId, newRatio: newRatio),
                          second: second.updateRatio(splitId: splitId, newRatio: newRatio))
        }
    }

    func removing(channelId: String) -> PaneNode? {
        switch self {
        case .leaf(let cid):
            return cid == channelId ? nil : self
        case .split(_, let dir, let ratio, let first, let second):
            let newFirst = first.removing(channelId: channelId)
            let newSecond = second.removing(channelId: channelId)
            if let f = newFirst, let s = newSecond {
                return .split(id: id, direction: dir, ratio: ratio, first: f, second: s)
            }
            return newFirst ?? newSecond
        }
    }

    func adjusting(channelId: String, delta: Double) -> PaneNode {
        switch self {
        case .leaf:
            return self
        case .split(let sid, let dir, let ratio, let first, let second):
            if first.contains(channelId) && second.contains(channelId) {
                let newRatio = max(0.1, min(0.9, ratio + delta))
                return .split(id: sid, direction: dir, ratio: newRatio, first: first, second: second)
            }
            if first.contains(channelId) {
                return .split(id: sid, direction: dir, ratio: ratio,
                              first: first.adjusting(channelId: channelId, delta: delta),
                              second: second)
            }
            if second.contains(channelId) {
                return .split(id: sid, direction: dir, ratio: ratio,
                              first: first,
                              second: second.adjusting(channelId: channelId, delta: delta))
            }
            return self
        }
    }
}

// MARK: - Command Snippets

struct CommandSnippet: Codable, Identifiable, Equatable {
    let id: String
    var name: String
    var command: String
    var description: String
    var tags: [String]
    var serverId: String?
    var createdAt: Date
    var updatedAt: Date

    static func == (lhs: CommandSnippet, rhs: CommandSnippet) -> Bool {
        lhs.id == rhs.id
    }
}

// MARK: - Port Forwarding

struct PortForwardRule: Codable, Identifiable, Equatable {
    let id: String
    let serverId: String
    let localPort: UInt16
    let remoteHost: String
    let remotePort: UInt16
    var enabled: Bool

    var description: String {
        "127.0.0.1:\(localPort) → \(remoteHost):\(remotePort)"
    }

    static func == (lhs: PortForwardRule, rhs: PortForwardRule) -> Bool {
        lhs.id == rhs.id
    }
}

struct CommandSnippetInput: Codable {
    var name: String
    var command: String
    var description: String
    var tags: [String]
    var serverId: String?
}

// MARK: - Keyword Highlighting

struct KeywordHighlight: Codable, Identifiable, Equatable {
    let id: String
    var pattern: String
    var colorHex: String
    var enabled: Bool

    static let pluginIDPrefix = "plugin:"
    static let legacyDefaultIDs: Set<String> = ["err", "warn", "fail", "success", "fatal", "panic"]

    static let defaults: [KeywordHighlight] = [
        KeywordHighlight(id: "err", pattern: "ERROR", colorHex: "#FF4444", enabled: true),
        KeywordHighlight(id: "warn", pattern: "WARN(ING)?", colorHex: "#FFAA00", enabled: true),
        KeywordHighlight(id: "fail", pattern: "fail(ed|ure)?", colorHex: "#FF6644", enabled: true),
        KeywordHighlight(id: "success", pattern: "success(ful(ly)?)?", colorHex: "#44DD44", enabled: true),
        KeywordHighlight(id: "fatal", pattern: "FATAL", colorHex: "#FF0044", enabled: true),
        KeywordHighlight(id: "panic", pattern: "panic", colorHex: "#FF0044", enabled: true),
        KeywordHighlight(id: "critical", pattern: #"\b(CRITICAL|EMERG|ALERT)\b"#, colorHex: "#FF0044", enabled: true),
        KeywordHighlight(id: "exception", pattern: #"Exception\b|\bTraceback\b"#, colorHex: "#FF5555", enabled: true),
        KeywordHighlight(id: "denied", pattern: #"\b(denied|refused|unauthorized|forbidden)\b"#, colorHex: "#FF6B6B", enabled: true),
        KeywordHighlight(id: "timeout", pattern: #"\b(timeout|timed out|unreachable)\b"#, colorHex: "#FF9F0A", enabled: true),
        KeywordHighlight(id: "notfound", pattern: #"\b(not found|no such file)\b"#, colorHex: "#FF9F0A", enabled: true),
        KeywordHighlight(id: "info", pattern: #"\bINFO\b"#, colorHex: "#38BDF8", enabled: true),
        KeywordHighlight(id: "debug", pattern: #"\b(DEBUG|TRACE)\b"#, colorHex: "#A78BFA", enabled: true),
        KeywordHighlight(id: "ok", pattern: #"\b(OK|PASSED|CONNECTED|ONLINE)\b"#, colorHex: "#32D74B", enabled: true),
        KeywordHighlight(id: "ipv4", pattern: #"\b(?:\d{1,3}\.){3}\d{1,3}\b"#, colorHex: "#22D3EE", enabled: true),
    ]

    static let defaultIDs: Set<String> = Set(defaults.map(\.id))
    static let presetColorHexes: [String] = [
        "#FF4444", "#FF0044", "#FF9F0A", "#FFD60A",
        "#32D74B", "#22D3EE", "#38BDF8", "#A78BFA",
    ]

    var isPluginRule: Bool { id.hasPrefix(Self.pluginIDPrefix) }
    var isBuiltInRule: Bool { Self.defaultIDs.contains(id) }
    var isCustomRule: Bool { !isPluginRule && !isBuiltInRule }

    static func validatePattern(_ rawPattern: String) -> String? {
        let trimmed = rawPattern.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return "请输入关键词或正则表达式"
        }
        guard let regex = try? NSRegularExpression(pattern: trimmed, options: [.caseInsensitive]) else {
            return "正则表达式语法无效"
        }
        if regex.firstMatch(in: "", options: [], range: NSRange(location: 0, length: 0)) != nil {
            return "正则表达式不能匹配空字符串（例如多余的 | 或 .*）"
        }
        return nil
    }

    static func normalizedHex(_ rawHex: String, fallback: String = "#FF4444") -> String {
        var hex = rawHex.trimmingCharacters(in: CharacterSet.alphanumerics.inverted)
        if hex.count == 3 {
            hex = hex.map { "\($0)\($0)" }.joined()
        }
        guard hex.count == 6, UInt32(hex, radix: 16) != nil else {
            return fallback
        }
        return "#\(hex.uppercased())"
    }

    static func mergeNewDefaults(
        into saved: [KeywordHighlight],
        seededIDs: Set<String>?
    ) -> (highlights: [KeywordHighlight], seededIDs: Set<String>, didChangeHighlights: Bool) {
        var knownSeeded = seededIDs ?? legacyDefaultIDs
        let existingIDs = Set(saved.map(\.id))
        let existingNonPluginPatterns = Set(saved.filter { !$0.isPluginRule }.map { $0.pattern.lowercased() })
        let missing = defaults.filter {
            !knownSeeded.contains($0.id)
                && !existingIDs.contains($0.id)
                && !existingNonPluginPatterns.contains($0.pattern.lowercased())
        }
        knownSeeded.formUnion(defaultIDs)
        guard !missing.isEmpty else {
            return (saved, knownSeeded, false)
        }
        var merged = saved
        if let firstPluginIndex = merged.firstIndex(where: \.isPluginRule) {
            merged.insert(contentsOf: missing, at: firstPluginIndex)
        } else {
            merged.append(contentsOf: missing)
        }
        return (merged, knownSeeded, true)
    }
}

// MARK: - AI Configuration

enum AIExecutionPolicy: String, Codable, CaseIterable, Identifiable {
    case askEveryTime = "ask_every_time"
    case autoApproveSafe = "auto_approve_safe"
    case fullAuto = "full_auto"

    var id: String { rawValue }

    var label: String {
        switch self {
        case .askEveryTime: return "每次询问"
        case .autoApproveSafe: return "自动审批"
        case .fullAuto: return "完全执行"
        }
    }

    var shortDescription: String {
        switch self {
        case .askEveryTime: return "每条命令执行前都需手动确认"
        case .autoApproveSafe: return "只读诊断命令自动执行，变更与高危命令需确认"
        case .fullAuto: return "所有规划命令自动连续执行，随时可中止"
        }
    }

    var iconName: String {
        switch self {
        case .askEveryTime: return "hand.raised.fill"
        case .autoApproveSafe: return "checkmark.shield.fill"
        case .fullAuto: return "bolt.fill"
        }
    }
}

enum AIAgentCommandStatus: String, Codable, Equatable {
    case pending
    case running
    case succeeded
    case failed
    case rejected
    case canceled
}

struct AIAgentCommandStep: Identifiable, Codable, Equatable {
    let id: String
    var command: String
    var status: AIAgentCommandStatus
    var output: String
    var stderr: String
    var exitCode: Int32?
    var durationMs: UInt64?
    var truncated: Bool
    var isHighRisk: Bool
    var riskReason: String?
    var autoApproved: Bool
    var serverName: String?
    var host: String?
    var jobId: String?

    init(
        id: String = UUID().uuidString,
        command: String,
        status: AIAgentCommandStatus = .pending,
        output: String = "",
        stderr: String = "",
        exitCode: Int32? = nil,
        durationMs: UInt64? = nil,
        truncated: Bool = false,
        isHighRisk: Bool = false,
        riskReason: String? = nil,
        autoApproved: Bool = false,
        serverName: String? = nil,
        host: String? = nil,
        jobId: String? = nil
    ) {
        self.id = id
        self.command = command
        self.status = status
        self.output = output
        self.stderr = stderr
        self.exitCode = exitCode
        self.durationMs = durationMs
        self.truncated = truncated
        self.isHighRisk = isHighRisk
        self.riskReason = riskReason
        self.autoApproved = autoApproved
        self.serverName = serverName
        self.host = host
        self.jobId = jobId
    }
}

enum AIAgentStep: Identifiable, Codable, Equatable {
    case text(id: String, content: String)
    case command(AIAgentCommandStep)

    var id: String {
        switch self {
        case .text(let id, _): return id
        case .command(let step): return step.id
        }
    }
}

struct AIConfig: Codable {
    var endpoint: String
    var apiKey: String
    var model: String
    var enabled: Bool
    var executionPolicy: AIExecutionPolicy

    enum CodingKeys: String, CodingKey {
        case endpoint, apiKey, model, enabled, executionPolicy
    }

    init(
        endpoint: String,
        apiKey: String,
        model: String,
        enabled: Bool,
        executionPolicy: AIExecutionPolicy = .autoApproveSafe
    ) {
        self.endpoint = endpoint
        self.apiKey = apiKey
        self.model = model
        self.enabled = enabled
        self.executionPolicy = executionPolicy
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        endpoint = try container.decode(String.self, forKey: .endpoint)
        apiKey = try container.decode(String.self, forKey: .apiKey)
        model = try container.decode(String.self, forKey: .model)
        enabled = try container.decode(Bool.self, forKey: .enabled)
        executionPolicy = try container.decodeIfPresent(AIExecutionPolicy.self, forKey: .executionPolicy) ?? .autoApproveSafe
    }

    static let defaults = AIConfig(
        endpoint: "https://api.openai.com/v1",
        apiKey: "",
        model: "gpt-4o",
        enabled: false,
        executionPolicy: .autoApproveSafe
    )
}

struct AIChatMessage: Identifiable, Codable, Equatable {
    let id: String
    let role: String
    var content: String
    var timestamp: Date
    var reasoning: String?
    var steps: [AIAgentStep]?

    init(
        id: String,
        role: String,
        content: String,
        timestamp: Date,
        reasoning: String? = nil,
        steps: [AIAgentStep]? = nil
    ) {
        self.id = id
        self.role = role
        self.content = content
        self.timestamp = timestamp
        self.reasoning = reasoning
        self.steps = steps
    }

    var plainSummaryText: String {
        if let steps, !steps.isEmpty {
            return steps.compactMap { step in
                if case .text(_, let text) = step { return text }
                return nil
            }.joined(separator: "\n\n")
        }
        return content
    }
}

struct AICommandResult: Codable {
    let command: String
    let output: String
    let exitCode: Int32
}

struct AISession: Codable, Identifiable {
    let id: String
    let serverId: String
    var title: String
    var messages: [AIChatMessage]
    var createdAt: Date
    var updatedAt: Date

    static func create(serverId: String) -> AISession {
        AISession(
            id: UUID().uuidString,
            serverId: serverId,
            title: "",
            messages: [],
            createdAt: Date(),
            updatedAt: Date()
        )
    }
}

struct HistoryPoint: Identifiable {
    let id = UUID()
    let date: Date
    let cpu: Double
    let mem: Double
}

struct ServerProcess: Codable, Identifiable {
    let pid: UInt32
    let user: String
    let cpu: Double
    let mem: Double
    let vsz: UInt64
    let rss: UInt64
    let stat: String
    let command: String

    var id: UInt32 { pid }
}

func formatSize(_ bytes: UInt64) -> String {
    if bytes == 0 { return "-" }
    let units = ["B", "KB", "MB", "GB"]
    var i = 0
    var size = Double(bytes)
    while size >= 1024 && i < units.count - 1 {
        size /= 1024
        i += 1
    }
    return String(format: "%.1f %@", size, units[i])
}

extension Server {
    static let placeholder = Server(
        id: "", name: "", host: "", port: 0, group_name: "",
        auth_type: "", username: "", password: "", private_key: "",
        key_source: "", key_file_path: "", key_passphrase: "",
        credential_group_id: "", jump_server_id: "",
        folder_id: nil, is_pinned: false, pin_order: nil,
        last_connected_at: nil, last_attempted_at: nil,
        last_connection_result: nil, last_connection_error: nil,
        created_at: "", updated_at: ""
    )
}

extension Color {
    init?(hex: String) {
        var hexStr = hex.trimmingCharacters(in: CharacterSet.alphanumerics.inverted)
        if hexStr.count == 3 {
            hexStr = hexStr.map { "\($0)\($0)" }.joined()
        }
        if hexStr.count == 6 {
            hexStr = "FF" + hexStr
        }
        guard hexStr.count == 8, let rgb = UInt64(hexStr, radix: 16) else { return nil }
        self.init(
            red: Double((rgb >> 16) & 0xFF) / 255.0,
            green: Double((rgb >> 8) & 0xFF) / 255.0,
            blue: Double(rgb & 0xFF) / 255.0,
            opacity: Double((rgb >> 24) & 0xFF) / 255.0
        )
    }

    var hexRGBString: String? {
        guard let nsColor = NSColor(self).usingColorSpace(.sRGB) else { return nil }
        let r = Int((min(1, max(0, nsColor.redComponent)) * 255).rounded())
        let g = Int((min(1, max(0, nsColor.greenComponent)) * 255).rounded())
        let b = Int((min(1, max(0, nsColor.blueComponent)) * 255).rounded())
        return String(format: "#%02X%02X%02X", r, g, b)
    }
}
