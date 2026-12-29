import AgentKit
import Foundation

let arguments = Array(CommandLine.arguments.dropFirst())
if AgentCLI.isHelpRequest(arguments) {
    print(AgentCLI.helpText)
    exit(0)
}

let client = AgentSocketClient(socketPath: AgentPaths.socketPath)
do {
    try client.connect(timeout: 1)
} catch {
    var lastError: Error = error
    let executable = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath()
    let appBundle = executable
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
    let open = Process()
    open.executableURL = URL(fileURLWithPath: "/usr/bin/open")
    open.arguments = [appBundle.path]
    try? open.run()
    let deadline = Date().addingTimeInterval(10)
    var connected = false
    while Date() < deadline {
        do {
            try client.connect(timeout: 1)
            connected = true
            break
        } catch {
            lastError = error
        }
        Thread.sleep(forTimeInterval: 0.25)
    }
    if !connected {
        let message = "orbit-cli: cannot connect to Hostwren Agent gateway (\(lastError.localizedDescription)). Ensure Hostwren is running and the AI Agent gateway is enabled.\n"
        FileHandle.standardError.write(Data(message.utf8))
        exit(1)
    }
}

let sessions = AgentSessionFileStore(directory: AgentPaths.cliSessionsDirectory)
do {
    try AgentCLI.run(
        arguments: arguments,
        client: client,
        sessions: sessions,
        stdout: { print($0) },
        stderr: { FileHandle.standardError.write(Data(($0 + "\n").utf8)) }
    )
} catch {
    FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8))
    exit(1)
}
