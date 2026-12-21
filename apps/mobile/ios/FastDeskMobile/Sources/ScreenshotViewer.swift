import SwiftUI
import UIKit

/// The screenshot is a local inspection surface. Gestures never reach the remote desktop.
struct ScreenshotViewer: View {
    let image: UIImage
    let name: String
    let refreshing: Bool
    let refresh: () -> Void
    let close: () -> Void

    var body: some View {
        ZStack(alignment: .top) {
            Color.black.ignoresSafeArea()
            ZoomingPhoto(image: image, name: name).ignoresSafeArea()
            HStack {
                Button(action: close) {
                    Image(systemName: "xmark").frame(width: 44, height: 44)
                        .remoteSurface(Circle(), interactive: true)
                }.accessibilityLabel(mobileActionLabel("关闭", "Close"))
                Spacer()
                Button(action: refresh) {
                    Group {
                        if refreshing { ProgressView() }
                        else { Image(systemName: "arrow.clockwise") }
                    }.frame(width: 44, height: 44).remoteSurface(Circle(), interactive: true)
                }.disabled(refreshing).accessibilityLabel(mobileActionLabel("刷新截图", "Refresh Preview"))
            }.buttonStyle(.plain).padding(12)
        }
        .environment(\.colorScheme, .dark)
        .accessibilityAction(.escape, close)
    }
}

private struct ZoomingPhoto: UIViewRepresentable {
    let image: UIImage
    let name: String
    func makeUIView(context: Context) -> PhotoScrollView { PhotoScrollView(frame: .zero) }
    func updateUIView(_ view: PhotoScrollView, context: Context) {
        view.photo.accessibilityLabel = name
        if view.photo.image !== image {
            view.photo.image = image
            view.fitSize = .zero
            view.setNeedsLayout()
        }
    }
}

private final class PhotoScrollView: UIScrollView, UIScrollViewDelegate {
    let photo = UIImageView()
    var fitSize = CGSize.zero

    override init(frame: CGRect) {
        super.init(frame: frame)
        delegate = self
        contentInsetAdjustmentBehavior = .never
        maximumZoomScale = 4
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        photo.isAccessibilityElement = true
        addSubview(photo)
        let tap = UITapGestureRecognizer(target: self, action: #selector(doubleTap(_:)))
        tap.numberOfTapsRequired = 2
        addGestureRecognizer(tap)
    }

    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let image = photo.image, image.size.width > 0, image.size.height > 0,
              bounds.width > 0, bounds.height > 0 else { return }
        if fitSize != bounds.size {
            fitSize = bounds.size
            setZoomScale(1, animated: false)
            let scale = min(bounds.width / image.size.width, bounds.height / image.size.height)
            let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
            photo.frame = CGRect(origin: .zero, size: size)
            contentSize = size
        }
        centerPhoto()
    }

    private func centerPhoto() {
        photo.center = CGPoint(x: max(bounds.width, contentSize.width) / 2,
                               y: max(bounds.height, contentSize.height) / 2)
    }
    func viewForZooming(in scrollView: UIScrollView) -> UIView? { photo }
    func scrollViewDidZoom(_ scrollView: UIScrollView) { centerPhoto() }

    @objc private func doubleTap(_ tap: UITapGestureRecognizer) {
        let animate = !UIAccessibility.isReduceMotionEnabled
        if zoomScale > 1.01 { setZoomScale(1, animated: animate); return }
        let point = tap.location(in: photo)
        let width = bounds.width / 2.5
        let height = bounds.height / 2.5
        zoom(to: CGRect(x: point.x - width / 2, y: point.y - height / 2,
                        width: width, height: height), animated: animate)
    }
}
