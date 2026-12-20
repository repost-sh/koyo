import KoyoPhone
import KoyoWire
import SwiftUI

/// Whose work Koyo's colour themes are: each source, the themes that come from it, where it's
/// kept and its licence, and, a row away, the licence's text as the source words it.
struct AcknowledgementsView: View {
    @Environment(Phone.self) private var phone
    @Environment(\.palette) private var palette
    @State private var credits: [Acknowledgement] = []

    var body: some View {
        List {
            Section {
                ForEach(credits) { credit in
                    NavigationLink {
                        ScrollView {
                            if !credit.note.isEmpty {
                                Text(credit.note)
                                    .font(.footnote)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding([.horizontal, .top])
                            }
                            Text(credit.text)
                                .font(.footnote.monospaced())
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding()
                        }
                        .navigationTitle(credit.name)
                        .navigationBarTitleDisplayMode(.inline)
                    } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(credit.name)
                            Text("\(credit.licence) · \(credit.themes.joined(separator: ", "))")
                                .font(.footnote)
                                .foregroundStyle(palette.muted)
                        }
                    }
                }
            } footer: {
                Text(Words.acknowledgementsAbout)
            }
        }
        .navigationTitle(Words.acknowledgements)
        .navigationBarTitleDisplayMode(.inline)
        .task { credits = await phone.acknowledgements() }
    }
}
