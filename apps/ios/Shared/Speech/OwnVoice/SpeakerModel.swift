import Accelerate
import Foundation
import os

/// What a voice sounds like: 192 numbers of length 1. Two of the same person point the same way.
typealias Voiceprint = [Float]

/// Tells voices apart, on this device: ReDimNet2-B0 (THIRD_PARTY.md). On the processor, because
/// iOS forbids the graphics chip to an app in the background.
///
/// A keyboard may use about 60 MB and has little of it left. Core ML takes 20 MB of it for this
/// model of 3 MB. So BNNS compiles it once, into a file that is then only mapped: 0.2 MB, and 6 MB
/// for the 6 ms that it takes to hear 2 s of sound.
nonisolated final class SpeakerModel {
    /// The sound it takes at once: 2 s.
    static let window = 32_000
    private static let numbers = 192

    private let graph: bnns_graph_t
    private let context: bnns_graph_context_t
    private let workspace: Int
    private var sound = [Float](repeating: 0, count: window)

    /// The one in the app or the keyboard, compiled when this iPhone has not done it yet.
    static func bundled() -> SpeakerModel? {
        Bundle.main.url(forResource: "SpeakerVoice", withExtension: "mlmodelc")
            .flatMap { SpeakerModel($0, folder: AppGroup.folder) }
    }

    /// `folder` keeps what was compiled from `source`.
    init?(_ source: URL?, folder: URL) {
        guard let source, let file = Self.compiled(source, in: folder),
              let graph = Self.map(file) else { return nil }
        let context = BNNSGraphContextMake(graph)
        workspace = BNNSGraphContextGetWorkspaceSize(context, nil)
        (self.graph, self.context) = (graph, context)
        guard context.data != nil, workspace > 0, workspace < 20_000_000,
              BNNSGraphGetArgumentCount(graph, nil) == 2,
              BNNSGraphContextSetArgumentType(context, BNNSGraphArgumentTypePointer) == 0 else { return nil }
    }

    deinit {
        BNNSGraphContextDestroy(context)
        munmap(graph.data, graph.size)
    }

    /// The voice in 2 s of sound. `fill` writes them.
    func voice(_ fill: (UnsafeMutableBufferPointer<Float>) -> Void) -> Voiceprint? {
        guard Self.hasRoom(for: workspace), let room = mmap(nil, workspace, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0),
              room != MAP_FAILED else { return nil }
        defer { munmap(room, workspace) }
        var voice = Voiceprint(repeating: 0, count: Self.numbers)
        let status = voice.withUnsafeMutableBytes { voice in
            sound.withUnsafeMutableBufferPointer { sound in
                fill(sound)
                let input = UnsafeMutableRawBufferPointer(sound)
                var arguments = [bnns_graph_argument_t(), bnns_graph_argument_t()]
                // What comes out stands before what goes in.
                (arguments[0].data_ptr, arguments[0].data_ptr_size) = (voice.baseAddress!, voice.count)
                (arguments[1].data_ptr, arguments[1].data_ptr_size) = (input.baseAddress!, input.count)
                return BNNSGraphContextExecute(
                    context, nil, 2, &arguments, workspace, room.assumingMemoryBound(to: CChar.self))
            }
        }
        // A sound without any voice in it can end in numbers that are none.
        return status == 0 && voice.allSatisfy(\.isFinite) ? voice : nil
    }

    static func likeness(_ one: Voiceprint, _ other: Voiceprint) -> Float {
        one.count == other.count ? vDSP.dot(one, other) : 0
    }

    // MARK: Compiling

    /// What was compiled is only good for the system and the processor it was compiled on.
    private static func compiled(_ source: URL, in folder: URL) -> URL? {
        var system = utsname()
        uname(&system)
        let machine = withUnsafeBytes(of: &system.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        let weights = (try? source.appending(path: "weights/weight.bin").resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
        let name = "\(machine) \(ProcessInfo.processInfo.operatingSystemVersionString) \(weights)"
            .map { $0.isLetter || $0.isNumber ? $0 : "-" }
        let prefix = "speaker-voice-"
        let file = folder.appending(path: prefix + String(name))
        let files = FileManager.default
        if files.fileExists(atPath: file.path) { return file }

        guard hasRoom(for: 12_000_000) else { return nil }
        let new = folder.appending(path: "new-\(UUID().uuidString)")
        defer { try? files.removeItem(at: new) }
        let options = BNNSGraphCompileOptionsMakeDefault()
        defer { BNNSGraphCompileOptionsDestroy(options) }
        BNNSGraphCompileOptionsSetTargetSingleThread(options, true)
        BNNSGraphCompileOptionsSetOutputPath(options, new.path)
        let graph = BNNSGraphCompileFromFile(source.path, nil, options)
        guard let data = graph.data else { return nil }
        munmap(data, graph.size)
        for old in (try? files.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        where old.lastPathComponent.hasPrefix(prefix) { try? files.removeItem(at: old) }
        // Whole or not at all. Another process may have been faster.
        try? files.moveItem(at: new, to: file)
        return files.fileExists(atPath: file.path) ? file : nil
    }

    private static func map(_ file: URL) -> bnns_graph_t? {
        let handle = open(file.path, O_RDONLY)
        guard handle >= 0 else { return nil }
        defer { close(handle) }
        var about = stat()
        guard fstat(handle, &about) == 0, about.st_size > 0,
              let data = mmap(nil, Int(about.st_size), PROT_READ, MAP_PRIVATE, handle, 0), data != MAP_FAILED else { return nil }
        return bnns_graph_t(data: data, size: Int(about.st_size))
    }

    /// Whether iOS leaves this process so much more memory, and some to spare. A keyboard over its
    /// limit is ended, and the words with it.
    private static func hasRoom(for bytes: Int) -> Bool {
        #if os(iOS)
        // 0 in the simulator, which has no limit.
        let left = os_proc_available_memory()
        return left == 0 || left > bytes + 8_000_000
        #else
        return true
        #endif
    }
}
