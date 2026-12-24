@preconcurrency import AVFoundation
import KoyoPhone
import KoyoWire
import PhotosUI
import SwiftUI

/// What the person attaches to a message from.
enum Attaching: Hashable, CaseIterable {
    case photos, camera, files

    var name: String {
        switch self {
        case .photos: Words.photos
        case .camera: Words.camera
        case .files: Words.files
        }
    }

    var symbol: String {
        switch self {
        case .photos: "photo.fill.on.rectangle.fill"
        case .camera: "camera.fill"
        case .files: "doc.fill"
        }
    }

    var color: Color {
        switch self {
        case .photos: .blue
        case .camera: .primary
        case .files: .cyan
        }
    }

    /// Whether this phone has it: the Simulator has no camera.
    @MainActor var isOffered: Bool {
        self != .camera || Self.hasCamera
    }

    @MainActor private static let hasCamera =
        UIImagePickerController.isSourceTypeAvailable(.camera)

    /// Whether the person keeps it from the app. Photos and files are picked in iOS's own hands,
    /// which nothing keeps from it.
    var isDenied: Bool {
        guard self == .camera else { return false }
        return switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .denied, .restricted: true
        case .authorized, .notDetermined: false
        @unknown default: false
        }
    }
}

extension View {
    /// Opens iOS's own picker of what `attaching` names, over this, and puts what's picked, kept in
    /// the outbox, after `files`, which `attached` hears of.
    func attaches(
        from attaching: Binding<Attaching?>,
        to files: Binding<[FileToSend]>,
        attached: @escaping () -> Void = {}
    ) -> some View {
        modifier(Attaches(attaching: attaching, files: files, attached: attached))
    }
}

private struct Attaches: ViewModifier {
    @Binding var attaching: Attaching?
    @Binding var files: [FileToSend]
    let attached: () -> Void
    @State private var picked: [PhotosPickerItem] = []

    func body(content: Content) -> some View {
        content
            .photosPicker(
                isPresented: presents(.photos),
                selection: $picked,
                matching: .images
            )
            .fileImporter(
                isPresented: presents(.files),
                allowedContentTypes: [.item],
                allowsMultipleSelection: true
            ) { chosen in
                if case .success(let chosen) = chosen {
                    Task {
                        for file in chosen { attach(await Outbox.keep(file: file)) }
                    }
                }
            }
            .fullScreenCover(isPresented: presents(.camera)) {
                CameraCapture { photo in
                    if let photo {
                        Task { await take(photo) }
                    }
                    attaching = nil
                }
                .ignoresSafeArea()
            }
            .trouble(
                Words.cameraOff,
                inSettings: true,
                isPresented: Binding(
                    get: { attaching?.isDenied == true },
                    set: { if !$0 { attaching = nil } }
                )
            )
            .onChange(of: picked) { _, items in
                guard !items.isEmpty else { return }
                picked = []
                Task {
                    for item in items {
                        guard let data = try? await item.loadTransferable(type: Data.self),
                            let photo = UIImage(data: data)
                        else { continue }
                        await take(photo)
                    }
                }
            }
    }

    private func take(_ photo: UIImage) async {
        attach(await Outbox.keep(photo, named: Outbox.photoName(after: files)))
    }

    private func attach(_ file: FileToSend?) {
        guard let file else { return }
        files.append(file)
        attached()
    }

    private func presents(_ source: Attaching) -> Binding<Bool> {
        Binding(
            get: { attaching == source && !source.isDenied },
            set: { if !$0, attaching == source { attaching = nil } }
        )
    }
}

/// iOS's own camera, which hands on the photo taken and kept, nil when the person cancels.
private struct CameraCapture: UIViewControllerRepresentable {
    let taken: (UIImage?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {
        context.coordinator.taken = taken
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(taken: taken)
    }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate,
        UINavigationControllerDelegate
    {
        var taken: (UIImage?) -> Void

        init(taken: @escaping (UIImage?) -> Void) {
            self.taken = taken
        }

        func imagePickerController(
            _ picker: UIImagePickerController,
            didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
        ) {
            taken(info[.originalImage] as? UIImage)
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
            taken(nil)
        }
    }
}
