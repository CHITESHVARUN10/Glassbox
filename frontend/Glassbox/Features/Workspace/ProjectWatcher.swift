import CoreServices
import Foundation

/// Watches a project folder with FSEvents and reports changed paths (coalesced by FSEvents'
/// latency) on the main actor. Changes inside `.git` and heavy build folders are ignored.
nonisolated final class ProjectWatcher: @unchecked Sendable {
    private static let ignoredFolders: Set<String> = [
        ".git", "node_modules", ".build", "DerivedData", "target", ".venv", "venv", "__pycache__", ".next", ".turbo",
    ]

    private final class Box: @unchecked Sendable {
        let root: String
        let handler: @MainActor ([String]) -> Void
        init(root: String, handler: @escaping @MainActor ([String]) -> Void) {
            self.root = root
            self.handler = handler
        }
    }

    private var stream: FSEventStreamRef?
    private let box: Box
    private let queue = DispatchQueue(label: "app.glassbox.project-watcher")

    /// `onChange` gets project-relative paths. Returns `nil` if the folder can't be watched.
    init?(root: String, onChange: @escaping @MainActor ([String]) -> Void) {
        let root = ProjectWatcher.realPath(root)
        box = Box(root: root, handler: onChange)
        var context = FSEventStreamContext(
            version: 0,
            info: Unmanaged.passUnretained(box).toOpaque(),
            retain: nil,
            release: nil,
            copyDescription: nil
        )
        let callback: FSEventStreamCallback = { _, info, count, paths, _, _ in
            guard let info else { return }
            let box = Unmanaged<Box>.fromOpaque(info).takeUnretainedValue()
            let all = unsafeBitCast(paths, to: NSArray.self) as? [String] ?? []
            let relevant = all.prefix(count).compactMap { ProjectWatcher.relativePath($0, root: box.root) }
            guard !relevant.isEmpty else { return }
            let handler = box.handler
            Task { @MainActor in handler(relevant) }
        }
        let flags = UInt32(kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagWatchRoot)
        guard let stream = FSEventStreamCreate(
            nil, callback, &context, [root] as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0.35, flags
        ) else { return nil }
        self.stream = stream
        FSEventStreamSetDispatchQueue(stream, queue)
        FSEventStreamStart(stream)
    }

    deinit {
        guard let stream else { return }
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        FSEventStreamRelease(stream)
    }

    /// The path with every symlink resolved, the way FSEvents spells it (/private/tmp for
    /// /tmp). Foundation's `standardizingPath` and `resolvingSymlinksInPath` strip /private
    /// again, so this uses realpath(3).
    static func realPath(_ path: String) -> String {
        guard let resolved = realpath(path, nil) else { return (path as NSString).standardizingPath }
        defer { free(resolved) }
        return String(cString: resolved)
    }

    /// `path` relative to `root`, or `nil` when it's outside it or in an ignored folder.
    static func relativePath(_ path: String, root: String) -> String? {
        // FSEvents reports real paths; also accept the /private-less spelling of the same folder.
        var candidates = [root]
        if root.hasPrefix("/private/") { candidates.append(String(root.dropFirst("/private".count))) }
        guard let base = candidates.first(where: { path == $0 || path.hasPrefix($0 + "/") }) else { return nil }
        let relative = String(path.dropFirst(base.count)).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let components = relative.split(separator: "/")
        if components.contains(where: { ignoredFolders.contains(String($0)) }) { return nil }
        return relative
    }
}
