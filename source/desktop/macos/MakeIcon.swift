import Cocoa
let image = NSImage(size: NSSize(width: 1024, height: 1024))
image.lockFocus()
NSColor(calibratedRed: 0.06, green: 0.09, blue: 0.12, alpha: 1).setFill()
// iPadOS supplies the corner mask; its source icon needs an opaque full background.
if CommandLine.arguments.contains("--ipad") {
    NSBezierPath(rect: NSRect(x: 0, y: 0, width: 1024, height: 1024)).fill()
} else {
    NSBezierPath(roundedRect: NSRect(x: 32, y: 32, width: 960, height: 960), xRadius: 212, yRadius: 212).fill()
}
// Illuminated transport button with a dark metallic face.
func disc(_ radius: CGFloat) -> NSBezierPath {
    NSBezierPath(ovalIn: NSRect(x: 512-radius, y: 512-radius, width: 2*radius, height: 2*radius))
}
func gray(_ level: CGFloat) -> NSColor {
    NSColor(srgbRed: level, green: level, blue: level, alpha: 1)
}
let green = NSColor(srgbRed: 0.16, green: 1, blue: 0.26, alpha: 1)
NSGradient(starting: gray(0.04), ending: gray(0.34))!.draw(in: disc(457), angle: 90)
NSColor.black.setFill()
disc(446).fill()
NSGraphicsContext.saveGraphicsState()
let glow = NSShadow()
glow.shadowColor = green.withAlphaComponent(0.85)
glow.shadowBlurRadius = 44
glow.shadowOffset = .zero
glow.set()
green.setFill()
disc(425).fill()
NSGraphicsContext.restoreGraphicsState()
NSColor.black.setFill()
disc(365).fill()
NSGradient(colors: [gray(0.64), gray(0.12), gray(0.42)])!.draw(in: disc(345), angle: -72)
NSGradient(colors: [gray(0.33), gray(0.17), gray(0.09)])!.draw(in: disc(330), angle: -90)
NSColor.white.setFill()
let play = NSBezierPath()
play.move(to: NSPoint(x: 372, y: 735))
play.line(to: NSPoint(x: 520, y: 646))
play.line(to: NSPoint(x: 372, y: 557))
play.close()
play.fill()
for x in [552, 635] {
    NSBezierPath(rect: NSRect(x: x, y: 563, width: 49, height: 166)).fill()
}
let label = "CDJ" as NSString
let style: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 200, weight: .black), .foregroundColor: NSColor.white]
label.draw(at: NSPoint(x: (1024-label.size(withAttributes: style).width)/2, y: 282), withAttributes: style)
image.unlockFocus()
let bitmap = NSBitmapImageRep(data:image.tiffRepresentation!)!
var output = bitmap
if CommandLine.arguments.contains("--ipad") {
    let context = CGContext(data: nil, width: 1024, height: 1024,
                            bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpaceCreateDeviceRGB(),
                            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    context.draw(bitmap.cgImage!, in: CGRect(x: 0, y: 0, width: 1024, height: 1024))
    output = NSBitmapImageRep(cgImage: context.makeImage()!)
}
try output.representation(using:.png,properties:[:])!.write(to:URL(fileURLWithPath:CommandLine.arguments[1]))
