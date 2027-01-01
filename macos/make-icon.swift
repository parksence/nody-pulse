// Windows와 같은 모양의 앱 아이콘을 그려 iconset 폴더에 저장한다.
import AppKit

let out = URL(fileURLWithPath: CommandLine.arguments[1])
for (points, scale) in [16, 32, 128, 256, 512].flatMap({ [($0, 1), ($0, 2)] }) {
    let px = points * scale
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
    )!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let transform = NSAffineTransform()
    transform.scale(by: CGFloat(px) / 32)
    transform.concat()
    NSColor(srgbRed: 0x1F / 255, green: 0x6F / 255, blue: 0xF2 / 255, alpha: 1).setFill()
    // macOS 아이콘은 가장자리에 여백을 둔다.
    NSBezierPath(roundedRect: NSRect(x: 3, y: 3, width: 26, height: 26), xRadius: 6, yRadius: 6).fill()
    let line = NSBezierPath()
    line.move(to: NSPoint(x: 6.5, y: 15))
    for (x, y) in [(11.0, 15.0), (13.8, 22.5), (18.2, 9.0), (21.0, 15.0), (25.5, 15.0)] { line.line(to: NSPoint(x: x, y: y)) }
    line.lineWidth = 2.6
    line.lineCapStyle = .round
    line.lineJoinStyle = .round
    NSColor.white.setStroke()
    line.stroke()
    let name = "icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"
    try! rep.representation(using: .png, properties: [:])!.write(to: out.appendingPathComponent(name))
}
