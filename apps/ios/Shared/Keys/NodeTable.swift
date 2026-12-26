import Foundation

/// Finds the place a node of the word tree has in a list, without allocating while it is used.
nonisolated struct NodeTable {
    /// As many nodes as fit before looking one up gets slow. Whatever comes after these is left out.
    static let most = 6000

    private var slots = [(node: Int32, place: Int32)](repeating: (-1, 0), count: 8192)
    private var used: [Int] = []

    init() { used.reserveCapacity(4096) }

    /// The place of `node`, or nil after noting that it now has `newPlace`, if there is room for it.
    @inline(__always) mutating func place(of node: Int32, orSet newPlace: Int) -> Int? {
        var slot = Int((UInt32(bitPattern: node) &* 2_654_435_769) >> 19)
        while slots[slot].node != node {
            if slots[slot].node < 0 {
                guard newPlace < Self.most else { return nil }
                slots[slot] = (node, Int32(newPlace))
                used.append(slot)
                return nil
            }
            slot = (slot + 1) & (slots.count - 1)
        }
        return Int(slots[slot].place)
    }

    mutating func clear() {
        for slot in used { slots[slot].node = -1 }
        used.removeAll(keepingCapacity: true)
    }
}
