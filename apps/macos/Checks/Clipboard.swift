import AppKit

// Keep the backup outside the app under test, including non-text representations.
guard let name = ProcessInfo.processInfo.environment["INFLECT_PASTEBOARD"], !name.isEmpty else { exit(1) }
let board = NSPasteboard(name: .init(name))
typealias Contents = [[NSPasteboard.PasteboardType: Data]]
func snapshot() throws -> Contents {
    try (board.pasteboardItems ?? []).map { item in
        var copy: [NSPasteboard.PasteboardType: Data] = [:]
        for type in item.types {
            guard let data = item.data(forType: type) else { throw CocoaError(.fileReadUnknown) }
            copy[type] = data
        }
        return copy
    }
}

let version = board.changeCount
let original = try snapshot()
var environment = ProcessInfo.processInfo.environment
guard version == board.changeCount, let home = environment["INFLECT_HOME"] else { exit(1) }
environment["INFLECT_CHECK_CLIPBOARD_VERSION"] = String(version)
let process = Process()
process.environment = environment
process.executableURL = URL(filePath: CommandLine.arguments[1])
process.arguments = Array(CommandLine.arguments.dropFirst(2))
try process.run()
process.waitUntilExit()
if board.changeCount != version {
    // A user copy while recording or waiting for the workers to quit takes precedence.
    let receipt = URL(filePath: home).appending(path: "delivered-version")
    let delivered = try? String(contentsOf: receipt, encoding: .utf8)
    let items = original.map { content in
        let item = NSPasteboardItem()
        for (type, data) in content { item.setData(data, forType: type) }
        return item
    }
    guard delivered == String(board.changeCount) else {
        print("FAIL clipboard changed outside dictation, leaving it untouched")
        exit(1)
    }
    board.clearContents()
    if !items.isEmpty && !board.writeObjects(items) { exit(1) }
}
guard try snapshot() == original else { print("FAIL restoring clipboard"); exit(1) }
print("PASS clipboard restored, all items and representations match")
exit(process.terminationStatus)
