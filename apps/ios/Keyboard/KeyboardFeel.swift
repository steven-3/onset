import UIKit

/// What the hand feels. iOS plays none of it without Full Access.
struct KeyboardFeel {
    private let medium = UIImpactFeedbackGenerator(style: .medium)
    private let light = UIImpactFeedbackGenerator(style: .light)
    private let soft = UIImpactFeedbackGenerator(style: .soft)
    private let selection = UISelectionFeedbackGenerator()
    private let notice = UINotificationFeedbackGenerator()

    func play(_ feel: BarFeel) {
        switch feel {
        case .listening: medium.impactOccurred(intensity: 0.8)
        case .stopped: light.impactOccurred()
        case .inserted: notice.notificationOccurred(.success)
        case .cancelled: soft.impactOccurred(intensity: 0.5)
        case .atCancelPoint: selection.selectionChanged()
        case .warning: notice.notificationOccurred(.warning)
        case .resized: soft.impactOccurred(intensity: 0.4)
        }
    }
}
