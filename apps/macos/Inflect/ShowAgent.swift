import AppKit
import ImageIO
import InflectCore

/// Fetches what a card of Buddy shows. The engine says what, and makes the card of what comes back.
extension HelperAgent {
    func look(_ id: UInt64, of: FfiLook) {
        (images, looking) = ([:], id)
        Task { [weak self, engine, desk] in
            // Ends when the desk does not wait for it any more: Escape, the close button, another card.
            if case .map(let what, let place) = of {
                await self?.lookOnMap(what, in: place, id: id)
                return
            }
            if case .shot(let path) = of {
                let image = await ShownPicture.read(file: path)
                guard let self else { return }
                if looking == id, let image { images = [path: image] }
                return looked(.looked(id: id, found: image.map { .shot(width: UInt64($0.width), height: UInt64($0.height)) } ?? .nothing), id)
            }
            if case .mac(let part) = of {
                guard let self else { return }
                return looked(.looked(id: id, found: .mac(await mac.state(part))), id)
            }
            var done = await engine.look(id, of: of, desk: desk)
            // The desk asked for it. One that was given up meanwhile found nothing.
            if case .dictations(let wanted) = of, wanted.copies, case .looked(_, .dictations(var memory)) = done, let last = memory.all.first {
                memory.isCopied = copyText(last.text)
                done = .looked(id: id, found: .dictations(memory))
            }
            if case .looked(_, .pictures(let all)) = done, let self { done = .looked(id: id, found: await load(all, id: id)) }
            self?.looked(done, id)
        }
    }

    private func looked(_ done: FfiTalkDone, _ id: UInt64) {
        if looking == id { looking = nil }
        did(done)
    }

    private func lookOnMap(_ what: String, in place: String, id: UInt64) async {
        let size = MapParts.size
        let found: FfiFound
        do {
            let places = places
            let came = try await limited(to: .seconds(8)) { try await places.find(what, in: place, size: size) }
            if looking == id, let map = came.map { images = [MapParts.image: map] }
            found = came.spots.isEmpty ? .nothing : .map(came.spots)
        } catch is TimedOut { found = .failed(.tooSlow) } catch {
            // MapKit wraps what the network said.
            let all = [error as NSError] + ((error as NSError).underlyingErrors as [NSError])
            found = .failed(all.contains { $0.domain == NSURLErrorDomain && [NSURLErrorNotConnectedToInternet, NSURLErrorNetworkConnectionLost].contains($0.code) } ? .offline : .failed)
        }
        looked(.looked(id: id, found: found), id)
    }

    /// All at once. What does not come or is no picture is left out.
    private func load(_ all: [FfiFoundPicture], id: UInt64) async -> FfiFound {
        var loaded: [FfiFoundPicture] = [], made: [String: CGImage] = [:]
        let loads = all.map { [engine, desk] one in
            Task { await engine.picture(id, image: one.image, desk: desk) }
        }
        for (one, load) in zip(all, loads) {
            guard let bytes = await load.value, let image = await ShownPicture.read(bytes) else { continue }
            made[one.image] = image
            var one = one
            (one.width, one.height) = (UInt64(image.width), UInt64(image.height))
            loaded.append(one)
        }
        // Another card may be there by now, with pictures of its own.
        if looking == id { images = made }
        return loaded.isEmpty && !all.isEmpty ? .failed(.failed) : .pictures(loaded)
    }

    /// Nothing is kept of a card that is gone. A dictation only hides one that is pinned.
    func images(for show: FfiShow?, barFree: Bool) -> [String: CGImage] {
        guard show == nil else { return images }
        if looking == nil, barFree { images = [:] }
        return [:]
    }
}

private struct TimedOut: Error {}

/// Ends at the time, whether `work` hears of it or not.
private func limited<Value: Sendable>(to time: Duration, _ work: @escaping @MainActor () async throws -> Value) async throws -> Value {
    try await withCheckedThrowingContinuation { done in
        var waiting: CheckedContinuation<Value, any Error>? = done
        let task = Task {
            do {
                let value = try await work()
                waiting?.resume(returning: value)
            } catch { waiting?.resume(throwing: error) }
            waiting = nil
        }
        Task {
            try? await Task.sleep(for: time)
            waiting?.resume(throwing: TimedOut())
            waiting = nil
            task.cancel()
        }
    }
}

enum ShownPicture {
    @concurrent static func read(_ bytes: Data) async -> CGImage? { made(CGImageSourceCreateWithData(bytes as CFData, [kCGImageSourceShouldCache: false] as CFDictionary)) }

    @concurrent static func read(file path: String) async -> CGImage? { made(CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary)) }

    /// Never larger than a card needs it, whatever the file says it is.
    nonisolated static func made(_ source: CGImageSource?) -> CGImage? {
        guard let source else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true, kCGImageSourceThumbnailMaxPixelSize: 960,
        ] as CFDictionary)
    }
}
