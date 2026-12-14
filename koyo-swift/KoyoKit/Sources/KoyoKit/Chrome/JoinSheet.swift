import SwiftUI

extension View {
    /// The join screen over this one while `isPresented`, as Add Host and Join open it: it scans
    /// a host's code with `scanner` for `phone`, and goes once a code joined.
    func joinSheet(isPresented: Binding<Bool>, phone: Phone, scanner: any CodeScanner) -> some View
    {
        sheet(isPresented: isPresented) {
            JoinView(phone: phone, scanner: scanner) { isPresented.wrappedValue = false }
        }
    }
}
