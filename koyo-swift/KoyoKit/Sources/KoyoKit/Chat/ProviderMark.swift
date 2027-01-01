import KoyoWire
import SwiftUI

/// The brand icon of the agent a chat runs, matching the Mac composer's model chip and tabs
/// (`providers.rs`, `chat/claude.svg`, `chat/gemini.svg`, `chat/grok.svg`, `chat/opencode.svg`).
/// Branded marks sit on a white background even in dark theme so every AI lab logo stays crisp
/// and legible.
struct ProviderMark: View {
    let provider: Provider?
    var size: CGFloat = 13
    var monochrome = false
    var framed = true

    var body: some View {
        let inset: CGFloat = (!monochrome && framed) ? max(1.5, size * 0.14) : 0
        glyph
            .padding(inset)
            .frame(width: size, height: size)
            .background {
                if !monochrome, framed {
                    Color.white
                }
            }
            .clipShape(.rect(cornerRadius: max(2, size * 0.22), style: .continuous))
            .accessibilityHidden(true)
    }

    @ViewBuilder
    private var glyph: some View {
        switch provider {
        case .gemini, .antigravity:
            if monochrome {
                GeminiMark().fill(.primary)
            } else {
                GeminiMark()
                    .fill(
                        LinearGradient(
                            stops: [
                                .init(
                                    color: Color(uiColor: UIColor(rgb: 0x1BA1E3)),
                                    location: 0
                                ),
                                .init(
                                    color: Color(uiColor: UIColor(rgb: 0x5489D6)),
                                    location: 0.45
                                ),
                                .init(
                                    color: Color(uiColor: UIColor(rgb: 0x9B72CB)),
                                    location: 0.8
                                ),
                                .init(
                                    color: Color(uiColor: UIColor(rgb: 0xD96570)),
                                    location: 1
                                ),
                            ],
                            startPoint: UnitPoint(x: 28.0 / 248.0, y: 28.0 / 248.0),
                            endPoint: UnitPoint(x: 220.0 / 248.0, y: 220.0 / 248.0)
                        )
                    )
            }
        case .opencode:
            OpencodeMark(monochrome: monochrome)
        case .grok:
            GrokBuildMark(monochrome: monochrome)
        case .claude, .other, nil:
            ClaudeMark()
                .fill(
                    monochrome
                        ? AnyShapeStyle(.primary)
                        : AnyShapeStyle(Color(uiColor: UIColor(rgb: 0xD97757)))
                )
        }
    }
}

/// Grok Build's cube mark, traced from `koyo-rs/koyo/src/chat/grok.svg` (248 × 248).
private struct GrokBuildMark: View {
    let monochrome: Bool

    var body: some View {
        GrokBuildGlyph()
            .fill(
                monochrome ? AnyShapeStyle(.primary) : AnyShapeStyle(Color.black),
                style: FillStyle(eoFill: true)
            )
    }
}

/// Grok Build's hexagonal cube mark with its cursor cutout.
private struct GrokBuildGlyph: Shape {
    func path(in rect: CGRect) -> Path {
        let sx = rect.width / 248
        let sy = rect.height / 248
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + x * sx, y: rect.minY + y * sy)
        }
        var path = Path()
        path.move(to: pt(221.33, 63.14))
        path.addLine(to: pt(128.8, 9.72))
        path.addCurve(
            to: pt(119.19, 9.72),
            control1: pt(125.83, 8),
            control2: pt(122.16, 8)
        )
        path.addLine(to: pt(26.66, 63.14))
        path.addCurve(
            to: pt(22.62, 70.14),
            control1: pt(24.17, 64.58),
            control2: pt(22.62, 67.25)
        )
        path.addLine(to: pt(22.62, 177.86))
        path.addCurve(
            to: pt(26.66, 184.86),
            control1: pt(22.62, 180.75),
            control2: pt(24.17, 183.42)
        )
        path.addLine(to: pt(119.2, 238.28))
        path.addCurve(
            to: pt(128.8, 238.28),
            control1: pt(122.17, 240),
            control2: pt(125.83, 240)
        )
        path.addLine(to: pt(221.34, 184.86))
        path.addCurve(
            to: pt(225.38, 177.86),
            control1: pt(223.83, 183.42),
            control2: pt(225.38, 180.75)
        )
        path.addLine(to: pt(225.38, 70.14))
        path.addCurve(
            to: pt(221.34, 63.14),
            control1: pt(225.38, 67.25),
            control2: pt(223.83, 64.58)
        )
        path.closeSubpath()
        path.move(to: pt(215.52, 74.45))
        path.addLine(to: pt(126.19, 229.17))
        path.addCurve(
            to: pt(124, 228.58),
            control1: pt(125.59, 230.21),
            control2: pt(124, 229.79)
        )
        path.addLine(to: pt(124, 127.27))
        path.addCurve(
            to: pt(121.16, 122.36),
            control1: pt(124, 125.25),
            control2: pt(122.91, 123.38)
        )
        path.addLine(to: pt(33.43, 71.71))
        path.addCurve(
            to: pt(34.02, 69.51),
            control1: pt(32.39, 71.11),
            control2: pt(32.81, 69.51)
        )
        path.addLine(to: pt(212.67, 69.51))
        path.addCurve(
            to: pt(215.52, 74.46),
            control1: pt(215.21, 69.51),
            control2: pt(216.79, 72.26)
        )
        path.closeSubpath()
        return path
    }
}

/// OpenCode's nested square mark, traced from `koyo-rs/koyo/src/chat/opencode.svg` (512 × 512).
private struct OpencodeMark: View {
    let monochrome: Bool

    var body: some View {
        Canvas { context, size in
            let sx = size.width / 512
            let sy = size.height / 512
            let inner = CGRect(x: 192 * sx, y: 224 * sy, width: 128 * sx, height: 128 * sy)
            context.fill(
                Path(inner),
                with: monochrome
                    ? .style(.primary.opacity(0.4))
                    : .color(Color(uiColor: UIColor(rgb: 0x9A9898)))
            )
            var frame = Path()
            frame.addRect(CGRect(x: 128 * sx, y: 96 * sy, width: 256 * sx, height: 320 * sy))
            frame.addRect(CGRect(x: 192 * sx, y: 160 * sy, width: 128 * sx, height: 192 * sy))
            context.fill(
                frame,
                with: monochrome
                    ? .style(.primary)
                    : .color(Color(uiColor: UIColor(rgb: 0x131010))),
                style: FillStyle(eoFill: true)
            )
        }
    }
}

/// Gemini's four-point star, traced from `koyo-rs/koyo/src/chat/gemini.svg` (248 × 248).
private struct GeminiMark: Shape {
    func path(in rect: CGRect) -> Path {
        let sx = rect.width / 248
        let sy = rect.height / 248
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + x * sx, y: rect.minY + y * sy)
        }
        var path = Path()
        path.move(to: pt(124, 8))
        path.addCurve(to: pt(240, 124), control1: pt(128.5, 76), control2: pt(172, 119.5))
        path.addCurve(to: pt(124, 240), control1: pt(172, 128.5), control2: pt(128.5, 172))
        path.addCurve(to: pt(8, 124), control1: pt(119.5, 172), control2: pt(76, 128.5))
        path.addCurve(to: pt(124, 8), control1: pt(76, 119.5), control2: pt(119.5, 76))
        path.closeSubpath()
        return path
    }
}

/// Claude's starburst mark, traced from `koyo-rs/koyo/src/chat/claude.svg` (248 × 248).
private struct ClaudeMark: Shape {
    private static let leadingVertices: [(CGFloat, CGFloat)] = [
        (52.4285, 162.873), (98.7844, 136.879), (99.5485, 134.602), (98.7844, 133.334),
        (96.4921, 133.334), (88.7237, 132.862), (62.2346, 132.153), (39.3113, 131.207),
        (17.0249, 130.026), (11.4214, 128.844), (6.2, 121.873), (6.7094, 118.447),
        (11.4214, 115.257), (18.171, 115.847), (33.0711, 116.911), (55.485, 118.447),
        (71.6586, 119.392), (95.728, 121.873), (99.5485, 121.873), (100.058, 120.337),
        (98.7844, 119.392), (97.7656, 118.447), (74.5877, 102.732), (49.4995, 86.1905),
        (36.3823, 76.62), (29.3779, 71.7757), (25.8121, 67.2858), (24.2839, 57.3608),
        (30.6515, 50.2716), (39.3113, 50.8623), (41.4763, 51.4531), (50.2636, 58.1879),
        (68.9842, 72.7209), (93.4357, 90.6804), (97.0015, 93.6343), (98.4374, 92.6652),
        (98.6571, 91.9801), (97.0015, 89.2625), (83.757, 65.2772), (69.621, 40.8192),
        (63.2534, 30.6579), (61.5978, 24.632),
    ]

    private static let trailingVertices: [(CGFloat, CGFloat)] = [
        (67.8381, 7.49965), (71.9133, 6.19995), (81.7193, 7.49965), (85.7946, 11.0443),
        (91.9074, 24.9865), (101.714, 46.8451), (116.996, 76.62), (121.453, 85.4816),
        (123.873, 93.6343), (124.764, 96.1155), (126.292, 96.1155), (126.292, 94.6976),
        (127.566, 77.9197), (129.858, 57.3608), (132.15, 30.8942), (132.915, 23.4505),
        (136.608, 14.4708), (143.994, 9.62643), (149.725, 12.344), (154.437, 19.0788),
        (153.8, 23.4505), (150.998, 41.6463), (145.522, 70.1215), (141.957, 89.2625),
        (143.994, 89.2625), (146.414, 86.7813), (156.093, 74.0206), (172.266, 53.698),
        (179.398, 45.6635), (187.803, 36.802), (193.152, 32.5484), (203.34, 32.5484),
        (210.726, 43.6549), (207.415, 55.1159), (196.972, 68.3492), (188.312, 79.5739),
        (175.896, 96.2095), (168.191, 109.585), (168.882, 110.689), (170.738, 110.53),
        (198.755, 104.504), (213.91, 101.787), (231.994, 98.7149), (240.144, 102.496),
        (241.036, 106.395), (237.852, 114.311), (218.495, 119.037), (195.826, 123.645),
        (162.07, 131.592), (161.696, 131.893), (162.137, 132.547), (177.36, 133.925),
        (183.855, 134.279), (199.774, 134.279), (229.447, 136.524), (237.215, 141.605),
        (241.8, 147.867), (241.036, 152.711), (229.065, 158.737), (213.019, 154.956),
        (175.45, 145.977), (162.587, 142.787), (160.805, 142.787), (160.805, 143.85),
        (171.502, 154.366), (191.242, 172.089), (215.82, 195.011), (217.094, 200.682),
        (213.91, 205.172), (210.599, 204.699), (188.949, 188.394), (180.544, 181.069),
        (161.696, 165.118), (160.422, 165.118), (160.422, 166.772), (164.752, 173.152),
        (187.803, 207.771), (188.949, 218.405), (187.294, 221.832), (181.308, 223.959),
        (174.813, 222.777), (161.187, 203.754), (147.305, 182.486), (136.098, 163.345),
        (134.745, 164.2), (128.075, 235.42), (125.019, 239.082), (117.887, 241.8),
        (111.902, 237.31), (108.718, 229.984), (111.902, 215.452), (115.722, 196.547),
        (118.779, 181.541), (121.58, 162.873), (123.291, 156.636), (123.14, 156.219),
        (121.773, 156.449), (107.699, 175.752), (86.304, 204.699), (69.3663, 222.777),
        (65.291, 224.431), (58.2867, 220.768), (58.9235, 214.27), (62.8713, 208.48),
        (86.304, 178.705), (100.44, 160.155), (109.551, 149.507), (109.462, 147.967),
        (108.959, 147.924), (46.6977, 188.512), (35.6182, 189.93), (30.7788, 185.44),
        (31.4156, 178.115), (33.7079, 175.752),
    ]

    func path(in rect: CGRect) -> Path {
        let sx = rect.width / 248
        let sy = rect.height / 248
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + x * sx, y: rect.minY + y * sy)
        }
        var path = Path()
        guard let first = Self.leadingVertices.first else { return path }
        path.move(to: pt(first.0, first.1))
        for vertex in Self.leadingVertices.dropFirst() {
            path.addLine(to: pt(vertex.0, vertex.1))
        }
        path.addCurve(
            to: pt(60.579, 17.4246),
            control1: pt(60.9565, 22.1032),
            control2: pt(60.579, 20.0111)
        )
        for vertex in Self.trailingVertices {
            path.addLine(to: pt(vertex.0, vertex.1))
        }
        path.closeSubpath()
        return path
    }
}

extension UIColor {
    /// `rgb`, written as hex.
    fileprivate convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat((rgb >> 16) & 0xFF) / 255,
            green: CGFloat((rgb >> 8) & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255,
            alpha: 1
        )
    }
}
