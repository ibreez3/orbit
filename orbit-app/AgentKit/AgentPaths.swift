import Darwin
import Foundation

public enum AgentPaths {
    private static var environmentOverride: String? {
        let env = ProcessInfo.processInfo.environment
        if let value = env["HOSTWREN_AGENT_SUPPORT_DIR"], !value.isEmpty {
            return value
        }
        if let value = env["ORBIT_AGENT_SUPPORT_DIR"], !value.isEmpty {
            return value
        }
        return nil
    }

    public static var supportDirectory: URL {
        if let override = environmentOverride {
            return URL(fileURLWithPath: override, isDirectory: true)
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base
            .appendingPathComponent("Hostwren", isDirectory: true)
            .appendingPathComponent("agent", isDirectory: true)
    }

    public static var socketPath: String {
        supportDirectory.appendingPathComponent("agent.sock").path
    }

    public static var cliSessionsDirectory: URL {
        supportDirectory.appendingPathComponent("cli-sessions", isDirectory: true)
    }

    public static var auditLogURL: URL {
        supportDirectory.appendingPathComponent("audit.log")
    }

    /// Creates the agent support directory with owner-only permissions.
    public static func ensureSupportDirectory() throws {
        let fileManager = FileManager.default
        var isDirectory: ObjCBool = false
        if fileManager.fileExists(atPath: supportDirectory.path, isDirectory: &isDirectory) {
            guard isDirectory.boolValue else {
                throw CocoaError(.fileWriteFileExists)
            }
            try fileManager.setAttributes(
                [.posixPermissions: 0o700],
                ofItemAtPath: supportDirectory.path
            )
        } else {
            try fileManager.createDirectory(
                at: supportDirectory,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
        }
        guard environmentOverride == nil else { return }
        let base = fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let legacyDir = base
            .appendingPathComponent("Orbit", isDirectory: true)
            .appendingPathComponent("agent", isDirectory: true)
        migrateLegacyAgentDirectory(from: legacyDir, to: supportDirectory, fileManager: fileManager)
    }

    static func removeStaleSocketIfUnused(at socketPath: String) -> Bool {
        var st = stat()
        guard Darwin.lstat(socketPath, &st) == 0,
              (st.st_mode & S_IFMT) == S_IFSOCK else {
            return false
        }
        let maxPathBytes = MemoryLayout.size(ofValue: sockaddr_un().sun_path)
        let pathBytes = Array(socketPath.utf8)
        guard pathBytes.count < maxPathBytes else {
            return false
        }
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else {
            return false
        }
        defer { Darwin.close(fd) }
        let flags = Darwin.fcntl(fd, F_GETFL, 0)
        if flags >= 0 {
            _ = Darwin.fcntl(fd, F_SETFL, flags | O_NONBLOCK)
        }
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            raw.copyBytes(from: pathBytes)
        }
        let addrLen = socklen_t(MemoryLayout<sockaddr_un>.size)
        let result = withUnsafePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(fd, $0, addrLen)
            }
        }
        if result == 0 {
            return false
        }
        guard errno == ECONNREFUSED else {
            return false
        }
        return Darwin.unlink(socketPath) == 0
    }

    static func migrateLegacyAgentDirectory(
        from legacyDir: URL,
        to targetDir: URL,
        fileManager: FileManager = .default
    ) {
        _ = removeStaleSocketIfUnused(at: legacyDir.appendingPathComponent("agent.sock").path)
        let legacyAuditLog = legacyDir.appendingPathComponent("audit.log")
        let targetAuditLog = targetDir.appendingPathComponent("audit.log")
        if !fileManager.fileExists(atPath: targetAuditLog.path),
           fileManager.fileExists(atPath: legacyAuditLog.path) {
            try? fileManager.copyItem(at: legacyAuditLog, to: targetAuditLog)
            try? fileManager.setAttributes(
                [.posixPermissions: 0o600],
                ofItemAtPath: targetAuditLog.path
            )
        }
        let legacySessionsDir = legacyDir.appendingPathComponent("cli-sessions", isDirectory: true)
        let targetSessionsDir = targetDir.appendingPathComponent("cli-sessions", isDirectory: true)
        if !fileManager.fileExists(atPath: targetSessionsDir.path),
           let values = try? legacySessionsDir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
           values.isDirectory == true,
           values.isSymbolicLink != true {
            try? fileManager.copyItem(at: legacySessionsDir, to: targetSessionsDir)
            try? fileManager.setAttributes(
                [.posixPermissions: 0o700],
                ofItemAtPath: targetSessionsDir.path
            )
            if let entries = try? fileManager.contentsOfDirectory(
                at: targetSessionsDir,
                includingPropertiesForKeys: [.isRegularFileKey, .isSymbolicLinkKey]
            ) {
                for entry in entries {
                    let entryValues = try? entry.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
                    if entryValues?.isRegularFile == true && entryValues?.isSymbolicLink != true {
                        try? fileManager.setAttributes(
                            [.posixPermissions: 0o600],
                            ofItemAtPath: entry.path
                        )
                    }
                }
            }
        }
    }
}
