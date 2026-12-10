import Foundation

/// UTF-16 offsets of line starts, for O(log n) offset → line lookups.
nonisolated struct LineIndex: Equatable, Sendable {
    /// `starts[i]` is the UTF-16 offset where line `i` (0-based) begins. Always starts with 0.
    private(set) var starts: [Int] = [0]

    init() {}

    init(_ string: String) {
        var starts = [0]
        starts.reserveCapacity(string.utf16.count / 32 + 1)
        var offset = 0
        for unit in string.utf16 {
            offset += 1
            if unit == 0x0A { starts.append(offset) }
        }
        self.starts = starts
    }

    var lineCount: Int { starts.count }

    /// 0-based line containing `offset`.
    func line(containing offset: Int) -> Int {
        // Last start <= offset.
        var low = 0
        var high = starts.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if starts[mid] <= offset { low = mid } else { high = mid - 1 }
        }
        return low
    }

    /// 1-based line and column for a UTF-16 offset.
    func position(of offset: Int) -> (line: Int, column: Int) {
        let line = line(containing: offset)
        return (line + 1, offset - starts[line] + 1)
    }
}
