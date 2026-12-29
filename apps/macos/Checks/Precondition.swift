#if BEHAVIOR
import Foundation

/// Swift's own one says nothing in a release build. In a build with checks, a failed one names its place.
nonisolated func precondition(_ condition: @autoclosure () -> Bool, _ message: @autoclosure () -> String = "",
                              file: StaticString = #fileID, line: UInt = #line) {
    guard !condition() else { return }
    print("FAILED \(file):\(line) \(message())")
    fflush(stdout)
    Swift.preconditionFailure()
}
#endif
