import Darwin
import Foundation

public enum AgentSocketError: LocalizedError, Equatable {
    case pathTooLong(Int)
    case alreadyInUse(String)

    public var errorDescription: String? {
        switch self {
        case .pathTooLong(let maximum):
            return "Unix socket path must be shorter than \(maximum) bytes"
        case .alreadyInUse(let path):
            return "Another Hostwren instance is already listening on \(path)"
        }
    }
}

public final class AgentSocketServer {
    public typealias Handler = (AgentRequest, @escaping (AgentResponse) -> Void) -> Void

    public var onRequest: Handler?

    private struct FileIdentity: Equatable {
        let dev: dev_t
        let ino: ino_t
    }

    private enum SocketPathState {
        case missing
        case staleSocket
        case activeSocket
        case nonSocket
        case error(Int32)
    }

    private let socketPath: String
    private let acceptQueue = DispatchQueue(label: "com.hostwren.agent.socket.accept")
    private let stateLock = NSLock()
    private let connectionsLock = NSLock()
    private var connections: Set<Connection> = []
    private var listeningFD: Int32 = -1
    private var boundFileIdentity: FileIdentity?
    private var running = false
    private var acceptThread: Thread?

    public var isSocketHealthy: Bool {
        stateLock.lock()
        let active = running && listeningFD >= 0
        let identity = boundFileIdentity
        stateLock.unlock()
        guard active, let identity else { return false }
        var st = stat()
        guard Darwin.lstat(socketPath, &st) == 0 else { return false }
        return (st.st_mode & S_IFMT) == S_IFSOCK
            && st.st_dev == identity.dev
            && st.st_ino == identity.ino
    }

    public init(socketPath: String) {
        self.socketPath = socketPath
    }

    deinit {
        stop()
    }

    public func start() throws {
        stateLock.lock()
        let alreadyRunning = running
        stateLock.unlock()
        guard !alreadyRunning else { return }
        let maximumPathBytes = MemoryLayout.size(ofValue: sockaddr_un().sun_path)
        guard socketPath.utf8.count < maximumPathBytes else {
            throw AgentSocketError.pathTooLong(maximumPathBytes - 1)
        }
        let directory = URL(fileURLWithPath: socketPath).deletingLastPathComponent()
        try FileManager.default.createDirectory(
            at: directory,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        switch probeSocketPath(socketPath) {
        case .missing:
            break
        case .staleSocket:
            Darwin.unlink(socketPath)
        case .activeSocket:
            throw AgentSocketError.alreadyInUse(socketPath)
        case .nonSocket:
            throw posixError(EADDRINUSE)
        case .error(let code):
            throw posixError(code)
        }

        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw posixError()
        }

        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(socketPath.utf8)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            let count = min(pathBytes.count, raw.count - 1)
            raw.copyBytes(from: pathBytes.prefix(count))
        }
        let addressLength = socklen_t(MemoryLayout<sockaddr_un>.size)
        let bindResult = withUnsafePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                bind(fd, $0, addressLength)
            }
        }
        guard bindResult == 0 else {
            let code = errno
            close(fd)
            throw posixError(code)
        }
        guard chmod(socketPath, 0o600) == 0 else {
            let code = errno
            close(fd)
            unlink(socketPath)
            throw posixError(code)
        }
        guard listen(fd, 16) == 0 else {
            let code = errno
            close(fd)
            unlink(socketPath)
            throw posixError(code)
        }

        let flags = fcntl(fd, F_GETFL, 0)
        _ = fcntl(fd, F_SETFL, flags | O_NONBLOCK)

        var st = stat()
        let identity: FileIdentity?
        if Darwin.lstat(socketPath, &st) == 0, (st.st_mode & S_IFMT) == S_IFSOCK {
            identity = FileIdentity(dev: st.st_dev, ino: st.st_ino)
        } else {
            identity = nil
        }

        stateLock.lock()
        listeningFD = fd
        boundFileIdentity = identity
        running = true
        stateLock.unlock()
        let thread = Thread { [weak self] in
            self?.acceptLoop()
        }
        thread.name = "com.hostwren.agent.socket.accept"
        acceptThread = thread
        thread.start()
    }

    public func stop() {
        stateLock.lock()
        running = false
        let fd = listeningFD
        listeningFD = -1
        let identity = boundFileIdentity
        boundFileIdentity = nil
        stateLock.unlock()

        if fd >= 0 {
            shutdown(fd, SHUT_RDWR)
            Darwin.close(fd)
        }
        if let identity {
            var st = stat()
            if Darwin.lstat(socketPath, &st) == 0,
               (st.st_mode & S_IFMT) == S_IFSOCK,
               st.st_dev == identity.dev,
               st.st_ino == identity.ino {
                Darwin.unlink(socketPath)
            }
        }
        connectionsLock.lock()
        let active = connections
        connections.removeAll()
        connectionsLock.unlock()
        for connection in active {
            connection.close()
        }
    }

    private func currentAcceptState() -> (running: Bool, fd: Int32) {
        stateLock.lock()
        defer { stateLock.unlock() }
        return (running, listeningFD)
    }

    private func probeSocketPath(_ path: String) -> SocketPathState {
        var st = stat()
        guard Darwin.lstat(path, &st) == 0 else {
            return errno == ENOENT ? .missing : .error(errno)
        }
        guard (st.st_mode & S_IFMT) == S_IFSOCK else {
            return .nonSocket
        }
        let probeFD = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard probeFD >= 0 else {
            return .error(errno)
        }
        defer { Darwin.close(probeFD) }
        let flags = Darwin.fcntl(probeFD, F_GETFL, 0)
        if flags >= 0 {
            _ = Darwin.fcntl(probeFD, F_SETFL, flags | O_NONBLOCK)
        }
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(path.utf8)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            let count = min(pathBytes.count, raw.count - 1)
            raw.copyBytes(from: pathBytes.prefix(count))
        }
        let addressLength = socklen_t(MemoryLayout<sockaddr_un>.size)
        let result = withUnsafePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(probeFD, $0, addressLength)
            }
        }
        if result == 0 || errno == EINPROGRESS || errno == EAGAIN || errno == EWOULDBLOCK {
            return .activeSocket
        }
        if errno == ECONNREFUSED {
            return .staleSocket
        }
        return .error(errno)
    }

    private func acceptLoop() {
        while true {
            let state = currentAcceptState()
            guard state.running, state.fd >= 0 else { break }
            let client = accept(state.fd, nil, nil)
            if client < 0 {
                if !currentAcceptState().running { break }
                if errno == EAGAIN || errno == EWOULDBLOCK {
                    usleep(10_000)
                    continue
                }
                usleep(10_000)
                continue
            }
            let clientFlags = fcntl(client, F_GETFL, 0)
            if clientFlags >= 0 {
                _ = fcntl(client, F_SETFL, clientFlags & ~O_NONBLOCK)
            }
            let connection = Connection(fd: client)
            connection.onRequest = onRequest
            connection.onClose = { [weak self, weak connection] in
                guard let self, let connection else { return }
                self.connectionsLock.lock()
                self.connections.remove(connection)
                self.connectionsLock.unlock()
            }
            connectionsLock.lock()
            connections.insert(connection)
            connectionsLock.unlock()
            connection.start()
        }
    }

    private func posixError(_ code: Int32 = errno) -> Error {
        NSError(
            domain: NSPOSIXErrorDomain,
            code: Int(code),
            userInfo: [NSLocalizedDescriptionKey: String(cString: strerror(code))]
        )
    }

    private final class Connection: Hashable {
        var onRequest: Handler?
        var onClose: (() -> Void)?

        private let fd: Int32
        private let readQueue = DispatchQueue(label: "com.hostwren.agent.socket.connection.read")
        private let writeQueue = DispatchQueue(label: "com.hostwren.agent.socket.connection.write")
        private let stateLock = NSLock()
        private var open = true
        private var buffer = Data()

        init(fd: Int32) {
            self.fd = fd
        }

        static func == (lhs: Connection, rhs: Connection) -> Bool {
            lhs === rhs
        }

        func hash(into hasher: inout Hasher) {
            hasher.combine(ObjectIdentifier(self))
        }

        func start() {
            readQueue.async { [weak self] in
                self?.readLoop()
            }
        }

        func close() {
            stateLock.lock()
            guard open else {
                stateLock.unlock()
                return
            }
            open = false
            stateLock.unlock()
            shutdown(fd, SHUT_RDWR)
            Darwin.close(fd)
            onClose?()
        }

        private func readLoop() {
            var chunk = [UInt8](repeating: 0, count: 8192)
            while isOpen {
                let count = Darwin.read(fd, &chunk, chunk.count)
                if count <= 0 {
                    break
                }
                buffer.append(chunk, count: count)
                drainLines()
            }
            close()
        }

        private func drainLines() {
            while let newline = buffer.firstIndex(of: 0x0A) {
                let line = buffer[..<newline]
                buffer.removeSubrange(...newline)
                guard !line.isEmpty,
                      let request = try? JSONDecoder().decode(AgentRequest.self, from: Data(line)) else {
                    continue
                }
                guard let onRequest else { continue }
                onRequest(request) { [weak self] response in
                    self?.send(response)
                }
            }
        }

        private func send(_ response: AgentResponse) {
            guard let data = try? JSONEncoder().encode(response) else { return }
            var line = data
            line.append(0x0A)
            writeQueue.async { [weak self] in
                guard let self else { return }
                self.stateLock.lock()
                let isOpen = self.open
                self.stateLock.unlock()
                guard isOpen else { return }
                line.withUnsafeBytes { raw in
                    guard let base = raw.baseAddress else { return }
                    var offset = 0
                    while offset < raw.count {
                        let written = Darwin.write(
                            self.fd,
                            base.advanced(by: offset),
                            raw.count - offset
                        )
                        if written <= 0 { return }
                        offset += written
                    }
                }
            }
        }

        private var isOpen: Bool {
            stateLock.lock()
            defer { stateLock.unlock() }
            return open
        }
    }
}
