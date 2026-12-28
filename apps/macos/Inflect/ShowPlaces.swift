import AppKit
import InflectCore
import MapKit

/// What was found, with the picture of the map. Each `x` and `y` is a place on it.
struct FoundPlaces {
    let spots: [FfiSpot]
    let map: CGImage?
}

/// Maps, which the system has. It gets the words of the question that name a kind of place and where, and never where the
/// user is: Onset does not ask for Location Services.
protocol PlaceSource {
    /// `what` is empty for the place itself. Empty when there is nothing.
    func find(_ what: String, in place: String, size: CGSize) async throws -> FoundPlaces
}

final class MapKitPlaces: PlaceSource {
    /// How much of the world a map shows at least, in metres.
    private static let least: CLLocationDistance = 700

    func find(_ what: String, in place: String, size: CGSize) async throws -> FoundPlaces {
        guard let there = try await Self.search(place, near: nil).first else { return FoundPlaces(spots: [], map: nil) }
        var items = [there.item]
        var region = there.region
        if !what.isEmpty {
            // "Near the Eiffel Tower" is a walk, and "in Lisbon" is the city.
            let around = MKCoordinateRegion(center: region.center, latitudinalMeters: Self.least * 2, longitudinalMeters: Self.least * 2)
            region.span.latitudeDelta = max(region.span.latitudeDelta, around.span.latitudeDelta)
            region.span.longitudeDelta = max(region.span.longitudeDelta, around.span.longitudeDelta)
            items = Array(try await Self.search(what, near: region).map(\.item).filter { Self.reaches(region, $0.placemark.coordinate) }.prefix(5))
        }
        guard !items.isEmpty else { return FoundPlaces(spots: [], map: nil) }
        let snapshot = try await Self.snapshot(of: items.map(\.placemark.coordinate), whole: what.isEmpty ? region : nil, size: size)
        let spots = items.map { item in
            let at = item.placemark.coordinate, point = snapshot.point(for: at)
            return FfiSpot(name: item.name ?? place, address: Self.address(item.placemark, without: item.name), latitude: at.latitude, longitude: at.longitude,
                           x: point.x / size.width, y: point.y / size.height)
        }
        return FoundPlaces(spots: spots, map: snapshot.image.cgImage(forProposedRect: nil, context: nil, hints: nil))
    }

    private static func search(_ words: String, near region: MKCoordinateRegion?) async throws -> [(item: MKMapItem, region: MKCoordinateRegion)] {
        let request = MKLocalSearch.Request()
        request.naturalLanguageQuery = words
        request.resultTypes = region == nil ? [.address, .pointOfInterest] : .pointOfInterest
        if let region { request.region = region }
        do {
            let response = try await MKLocalSearch(request: request).start()
            return response.mapItems.map { ($0, response.boundingRegion) }
        } catch let error as MKError where error.code == .placemarkNotFound { return [] }
    }

    /// A search also finds what is far away, when there is nothing near.
    private static func reaches(_ region: MKCoordinateRegion, _ at: CLLocationCoordinate2D) -> Bool {
        abs(at.latitude - region.center.latitude) <= region.span.latitudeDelta && abs(at.longitude - region.center.longitude) <= region.span.longitudeDelta
    }

    private static func snapshot(of all: [CLLocationCoordinate2D], whole: MKCoordinateRegion?, size: CGSize) async throws -> MKMapSnapshotter.Snapshot {
        let options = MKMapSnapshotter.Options()
        options.size = size
        options.appearance = NSAppearance(named: .darkAqua)
        let map = MKStandardMapConfiguration(emphasisStyle: .muted)
        map.pointOfInterestFilter = .excludingAll
        options.preferredConfiguration = map
        if let whole { options.region = whole } else {
            var rect = MKMapRect.null
            for one in all { rect = rect.union(MKMapRect(origin: MKMapPoint(one), size: MKMapSize(width: 0, height: 0))) }
            let least = MKMapPointsPerMeterAtLatitude(all[0].latitude) * least
            // Room for the pins, and for the name of the map in its lower corner.
            options.mapRect = rect.insetBy(dx: -max(rect.width * 0.2, (least - rect.width) / 2), dy: -max(rect.height * 0.3, (least / 2 - rect.height) / 2))
        }
        return try await MKMapSnapshotter(options: options).start()
    }

    /// "Rua Garrett 1, Lisboa". A place that is a city has only its country.
    private static func address(_ place: MKPlacemark, without name: String?) -> String {
        let street = [place.thoroughfare, place.subThoroughfare].compactMap(\.self).joined(separator: " ")
        let all = street.isEmpty ? [place.locality, place.administrativeArea, place.country] : [street, place.locality]
        var parts: [String] = []
        for part in all.compactMap(\.self) where part != name && !parts.contains(part) { parts.append(part) }
        return parts.prefix(2).joined(separator: ", ")
    }
}

/// Made-up places on a drawn map, for the demo and the checks. Nothing asks Apple.
final class PlaceSample: PlaceSource {
    /// What it finds. Nil fails.
    var names: [String]? = ["Made-up Sushi", "Little Example", "The Sample Bar"]
    private(set) var asked: [(what: String, place: String)] = []

    func find(_ what: String, in place: String, size: CGSize) async throws -> FoundPlaces {
        asked.append((what, place))
        guard names != nil else { throw URLError(.notConnectedToInternet) }
        return made(what, in: place, size: size)
    }

    func made(_ what: String, in place: String, size: CGSize) -> FoundPlaces {
        let names = names ?? []
        let spots = (what.isEmpty ? names.isEmpty ? [] : [place] : names).enumerated().map { index, name in
            FfiSpot(name: name, address: "\(index + 1) Example Street, \(place)", latitude: 38.7 + Double(index) / 100, longitude: -9.1,
                    x: what.isEmpty ? 0.5 : 0.24 + 0.19 * Double(index), y: what.isEmpty ? 0.5 : [0.38, 0.62, 0.3, 0.55, 0.42][index % 5])
        }
        return FoundPlaces(spots: spots, map: spots.isEmpty ? nil : Self.drawn(size))
    }

    /// Streets, a park and a river.
    private static func drawn(_ size: CGSize) -> CGImage? {
        NSImage(size: size, flipped: false) { rect in
            NSColor(white: 0.17, alpha: 1).setFill()
            rect.fill()
            NSColor(red: 0.16, green: 0.24, blue: 0.19, alpha: 1).setFill()
            NSBezierPath(roundedRect: CGRect(x: rect.width * 0.62, y: rect.height * 0.55, width: rect.width * 0.2, height: rect.height * 0.35), xRadius: 6, yRadius: 6).fill()
            NSColor(red: 0.12, green: 0.2, blue: 0.29, alpha: 1).setStroke()
            let river = NSBezierPath()
            river.lineWidth = 26
            river.move(to: CGPoint(x: -20, y: rect.height * 0.1))
            river.curve(to: CGPoint(x: rect.width + 20, y: rect.height * 0.3), controlPoint1: CGPoint(x: rect.width * 0.4, y: rect.height * 0.3), controlPoint2: CGPoint(x: rect.width * 0.6, y: -rect.height * 0.1))
            river.stroke()
            NSColor(white: 0.28, alpha: 1).setStroke()
            for index in 0..<9 {
                let street = NSBezierPath(), at = CGFloat(index) / 8
                street.lineWidth = index % 3 == 0 ? 4 : 1.5
                street.move(to: CGPoint(x: rect.width * at, y: 0))
                street.line(to: CGPoint(x: rect.width * (at - 0.12), y: rect.height))
                street.move(to: CGPoint(x: 0, y: rect.height * at))
                street.line(to: CGPoint(x: rect.width, y: rect.height * (at + 0.1)))
                street.stroke()
            }
            return true
        }.cgImage(forProposedRect: nil, context: nil, hints: nil)
    }
}
