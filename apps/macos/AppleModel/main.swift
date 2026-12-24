// Runs Apple's on-device model for the engine. It reads the same requests on stdin and writes the
// same events on stdout as `inflect-llm-worker` (crates/inflect-llm/src/worker_protocol.rs), one
// JSON object a line. Where the model cannot be used, its first line is an error, and it ends.
import Foundation
import FoundationModels

setbuf(stdout, nil)
signal(SIGPIPE, SIG_IGN)

private func say(_ event: [String: Any]) {
    guard let line = try? JSONSerialization.data(withJSONObject: event) else { return }
    FileHandle.standardOutput.write(line + Data("\n".utf8))
}

private struct Request: Decodable {
    var cmd: String
    var id: UInt64?
    var system_prompt: String?
    var user_prompt: String?
    var max_tokens: Int?
}

@available(macOS 26.0, *)
private actor Writer {
    /// Apple's setting for turning the user's own text into other text.
    private let model = SystemLanguageModel(guardrails: .permissiveContentTransformations)
    /// A session remembers what it was asked, so each serves one request. Those here have read
    /// their instructions before the request comes: after a release two come in a row.
    private var ready: (instructions: String, sessions: [LanguageModelSession])?
    private var running: (id: UInt64, task: Task<Void, Never>)?

    var whyNot: String? {
        switch model.availability {
        case .available: nil
        case .unavailable(let reason): "\(reason)"
        }
    }

    private func prepare(_ instructions: String) {
        var sessions = ready.flatMap { $0.instructions == instructions ? $0.sessions : nil } ?? []
        while sessions.count < 2 {
            let session = LanguageModelSession(model: model, instructions: instructions)
            session.prewarm()
            sessions.append(session)
        }
        ready = (instructions, sessions)
    }

    private func next(_ instructions: String) -> LanguageModelSession {
        guard ready?.instructions == instructions, ready?.sessions.isEmpty == false else {
            return LanguageModelSession(model: model, instructions: instructions)
        }
        return ready!.sessions.removeFirst()
    }

    func start(id: UInt64, instructions: String, prompt: String, most: Int) {
        let asked = ContinuousClock.now
        // The engine only wants the instructions read.
        if most <= 1 {
            prepare(instructions)
            return done(since: asked)
        }
        let session = next(instructions)
        let options = GenerationOptions(samplingMode: .greedy, maximumResponseTokens: most)
        running = (id, Task {
            do {
                let text = try await session.respond(to: prompt, options: options).content
                try Task.checkCancellation()
                say(["type": "token", "text": text])
                done(since: asked)
            } catch {
                // An error stops the helper on the engine's side, so a request that only ran out
                // of words or was refused answers with nothing.
                if Task.isCancelled { say(["type": "cancelled"]) } else { done(since: asked) }
            }
            running = nil
            prepare(instructions)
        })
    }

    func cancel(id: UInt64) {
        if running?.id == id { running?.task.cancel() }
    }

    private func done(since asked: ContinuousClock.Instant) {
        let took = (ContinuousClock.now - asked) / .milliseconds(1)
        say(["type": "done", "infer_ms": UInt32(max(0, took)),
             "prompt_tokens": NSNull(), "completion_tokens": NSNull()])
    }
}

@available(macOS 26.0, *)
private func serve() async throws {
    let started = ContinuousClock.now
    let writer = Writer()
    if let whyNot = await writer.whyNot {
        say(["type": "error", "message": "apple model unavailable: \(whyNot)"])
        exit(1)
    }
    say(["type": "ready", "load_ms": UInt64(max(0, (ContinuousClock.now - started) / .milliseconds(1)))])
    for try await line in FileHandle.standardInput.bytes.lines {
        guard let request = try? JSONDecoder().decode(Request.self, from: Data(line.utf8)) else { continue }
        switch request.cmd {
        case "complete":
            await writer.start(id: request.id ?? 0, instructions: request.system_prompt ?? "",
                               prompt: request.user_prompt ?? "", most: request.max_tokens ?? 512)
        case "cancel": await writer.cancel(id: request.id ?? 0)
        case "shutdown": return
        default: continue
        }
    }
}

if #available(macOS 26.0, *) {
    try await serve()
} else {
    say(["type": "error", "message": "apple model unavailable: needs macOS 26"])
    exit(1)
}
