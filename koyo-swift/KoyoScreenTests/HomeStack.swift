import SwiftUI

@testable import KoyoKit

/// The home as `HomeView` lays it out, on a navigator the test drives: the list, and each
/// session's screen pushed on the navigation stack over it.
struct HomeStack: View {
    let navigator: Navigator
    @State private var status: CGFloat = 0
    @State private var width: CGFloat = 0

    var body: some View {
        @Bindable var navigator = navigator
        NavigationStack(path: $navigator.stack) {
            HomeList(status: status, screenWidth: width, failures: [:]) { _, _ in }
                .navigationDestination(for: Route.self) { route in
                    SessionScreen(
                        route: route,
                        status: status,
                        screenWidth: width,
                        initialBottom: 0
                    )
                }
        }
        .background {
            GeometryReader { window in
                Color.clear
                    .onChange(of: window.safeAreaInsets.top, initial: true) { _, now in
                        status = now
                    }
                    .onChange(of: window.size.width, initial: true) { _, now in
                        width = now
                    }
            }
        }
        .environment(navigator)
    }
}
