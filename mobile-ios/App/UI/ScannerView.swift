import AVFoundation
import SwiftUI

/// Shows the camera until it sees a QR code. Only the text of the code leaves this view.
struct ScannerView: UIViewRepresentable {
    let onFound: (String) -> Void
    let onFailed: () -> Void

    final class PreviewView: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

        func show(_ session: AVCaptureSession) {
            guard let preview = layer as? AVCaptureVideoPreviewLayer else { return }
            preview.session = session
            preview.videoGravity = .resizeAspectFill
        }
    }

    func makeCoordinator() -> CodeCamera {
        CodeCamera()
    }

    func makeUIView(context: Context) -> PreviewView {
        let view = PreviewView()
        view.show(context.coordinator.session)
        context.coordinator.start(onFound: onFound, onFailed: onFailed)
        return view
    }

    func updateUIView(_ view: PreviewView, context: Context) {}

    static func dismantleUIView(_ view: PreviewView, coordinator: CodeCamera) {
        coordinator.stop()
    }
}

/// The session is set up and run on `queue`, as starting it takes a while.
final class CodeCamera: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
    let session = AVCaptureSession()
    private let queue = DispatchQueue(label: "camera")
    @MainActor private var onFound: ((String) -> Void)?

    @MainActor
    func start(onFound: @escaping (String) -> Void, onFailed: @escaping () -> Void) {
        self.onFound = onFound
        Task {
            let isRunning = await withCheckedContinuation { waiting in
                queue.async { waiting.resume(returning: self.run()) }
            }
            if !isRunning { onFailed() }
        }
    }

    @MainActor
    func stop() {
        onFound = nil
        queue.async { self.session.stopRunning() }
    }

    private func run() -> Bool {
        guard let camera = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: camera) else { return false }
        let output = AVCaptureMetadataOutput()
        guard session.canAddInput(input), session.canAddOutput(output) else { return false }
        session.addInput(input)
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: queue)
        guard output.availableMetadataObjectTypes.contains(.qr) else { return false }
        output.metadataObjectTypes = [.qr]
        session.startRunning()
        return true
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
        guard let text = objects.lazy.compactMap({ ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }).first else { return }
        Task { @MainActor in
            // Only the first one: more may be on their way.
            let found = onFound
            onFound = nil
            found?(text)
        }
    }
}
