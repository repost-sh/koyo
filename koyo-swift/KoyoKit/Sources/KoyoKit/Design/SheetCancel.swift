import SwiftUI

/// A sheet's Cancel, in its toolbar's place for it, which `cancel` does.
struct SheetCancel: ToolbarContent {
    let cancel: () -> Void

    var body: some ToolbarContent {
        ToolbarItem(placement: .cancellationAction) {
            Button(Words.cancel, systemImage: "xmark", action: cancel)
        }
    }
}
