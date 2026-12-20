import SwiftUI

/// The screens open over the monitor list; the last one shows.
@MainActor @Observable final class Nav {
    private(set) var open: [AnyView] = []

    func push(_ screen: some View) { open.append(AnyView(screen)) }

    func back() { _ = open.popLast() }
}
