import SwiftUI

extension View {
    /// The join screen over this one while `isPresented`, as Add Host and Join open it: it takes a
    /// host's code, scanned or typed, and goes once a code joined.
    func joinSheet(isPresented: Binding<Bool>) -> some View {
        sheet(isPresented: isPresented) {
            JoinView { isPresented.wrappedValue = false }
        }
    }
}
