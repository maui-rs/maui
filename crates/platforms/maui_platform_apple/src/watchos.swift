import SwiftUI

// SwiftUI owns only the system surface. All view state, layout, hit testing
// and painting are supplied by the MAUI application.
@MainActor private final class Frames: ObservableObject {
    static let shared = Frames()
    @Published var revision: UInt = 0
    fileprivate var dragging = false
    @Published var crown = 0.0
    private var pending = false

    func schedule() {
        guard !pending else { return }
        pending = true
        DispatchQueue.main.async { [self] in
            pending = false
            revision &+= 1
        }
    }
}

private struct WatchSurface: View {
    @ObservedObject private var frames = Frames.shared
    @Environment(\.displayScale) private var scale
    @Environment(\.scenePhase) private var phase

    var body: some View {
        let revision = frames.revision
        Canvas(opaque: false, rendersAsynchronously: false) { context, size in
            _ = revision
            guard Thread.isMainThread, size.width > 0, size.height > 0 else { return }
            context.withCGContext { cg in
                maui_apple_frame(Unmanaged.passUnretained(cg).toOpaque(),
                    Int32((size.width * scale).rounded()), Int32((size.height * scale).rounded()), Float(scale))
            }
        }
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { value in
            maui_apple_touch(frames.dragging ? 2 : 0, Float(value.location.x * scale), Float(value.location.y * scale))
            frames.dragging = true
            frames.schedule()
        }.onEnded { value in
            maui_apple_touch(1, Float(value.location.x * scale), Float(value.location.y * scale))
            frames.dragging = false
            frames.schedule()
        })
        .focusable(true)
        .digitalCrownRotation($frames.crown, from: -1000000, through: 1000000, by: 1,
                              sensitivity: .medium, isContinuous: false, isHapticFeedbackEnabled: true)
        .onChange(of: frames.crown) { previous, current in
            maui_apple_crown(Float(previous - current) * 12)
            frames.schedule()
        }
        .onChange(of: phase, initial: true) { _, next in
            if next != .active && frames.dragging {
                maui_apple_touch(3, 0, 0)
                frames.dragging = false
            }
            maui_apple_activity(next == .active ? 1 : 0)
            if next == .active { frames.schedule() }
        }
    }
}

private struct WatchApplication: App {
    var body: some Scene { WindowGroup { WatchSurface() } }
}

@MainActor @_cdecl("maui_apple_run")
public func runApplication() { WatchApplication.main() }

@MainActor @_cdecl("maui_apple_invalidate")
public func invalidateFrame() { Frames.shared.schedule() }
