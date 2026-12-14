import SwiftUI

extension View {
    /// A line across the top of a screen: what keeps the screen from working as it should.
    func banner() -> some View {
        padding(8).frame(maxWidth: .infinity).background(.regularMaterial)
    }
}
