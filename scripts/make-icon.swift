// Draws the FloatNotes app icon (1024×1024 PNG) with AppKit.
// usage: swift scripts/make-icon.swift <out.png>
import AppKit

let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "icon.png"
let size: CGFloat = 1024

let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: Int(size), pixelsHigh: Int(size),
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

func rgb(_ hex: UInt32, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255,
            blue: CGFloat(hex & 0xff) / 255, alpha: a)
}

// Background squircle (macOS icon grid: 824pt body inside a 1024 canvas).
let body = NSRect(x: 100, y: 100, width: 824, height: 824)
let bg = NSBezierPath(roundedRect: body, xRadius: 186, yRadius: 186)
let shadow = NSShadow()
shadow.shadowBlurRadius = 28
shadow.shadowOffset = NSSize(width: 0, height: -12)
shadow.shadowColor = rgb(0x000000, 0.35)
NSGraphicsContext.saveGraphicsState()
shadow.set()
rgb(0x2b8fc4).setFill()
bg.fill()
NSGraphicsContext.restoreGraphicsState()
NSGradient(colors: [rgb(0x6ad6f7), rgb(0x2f97cc), rgb(0x1c6b9b)])!.draw(in: bg, angle: -70)

// Soft "hills" like a desktop wallpaper.
NSGraphicsContext.saveGraphicsState()
bg.addClip()
let hill = NSBezierPath()
hill.move(to: NSPoint(x: 100, y: 330))
hill.curve(to: NSPoint(x: 924, y: 300), controlPoint1: NSPoint(x: 360, y: 470), controlPoint2: NSPoint(x: 640, y: 180))
hill.line(to: NSPoint(x: 924, y: 100))
hill.line(to: NSPoint(x: 100, y: 100))
hill.close()
rgb(0x0f4f78, 0.35).setFill()
hill.fill()
NSGraphicsContext.restoreGraphicsState()

// The floating panel: header card + content card hugging the right edge.
let panelX: CGFloat = 430
let panelW: CGFloat = 430
func card(_ r: NSRect, _ color: NSColor) {
    let p = NSBezierPath(roundedRect: r, xRadius: 34, yRadius: 34)
    let s = NSShadow()
    s.shadowBlurRadius = 30
    s.shadowOffset = NSSize(width: 0, height: -10)
    s.shadowColor = rgb(0x000000, 0.4)
    NSGraphicsContext.saveGraphicsState()
    s.set()
    color.setFill()
    p.fill()
    NSGraphicsContext.restoreGraphicsState()
}
card(NSRect(x: panelX, y: 708, width: panelW, height: 120), rgb(0x3a3e41))
card(NSRect(x: panelX, y: 196, width: panelW, height: 478), rgb(0x2b2f32))

// "+" button in the header.
let plusC = NSPoint(x: panelX + panelW - 70, y: 768)
rgb(0x45494d).setFill()
NSBezierPath(ovalIn: NSRect(x: plusC.x - 36, y: plusC.y - 36, width: 72, height: 72)).fill()
let plus = NSBezierPath()
plus.lineWidth = 11
plus.lineCapStyle = .round
plus.move(to: NSPoint(x: plusC.x - 17, y: plusC.y)); plus.line(to: NSPoint(x: plusC.x + 17, y: plusC.y))
plus.move(to: NSPoint(x: plusC.x, y: plusC.y - 17)); plus.line(to: NSPoint(x: plusC.x, y: plusC.y + 17))
rgb(0x5ec35e).setStroke()
plus.stroke()

// Title bar text placeholder.
rgb(0xe8e9ea, 0.9).setFill()
NSBezierPath(roundedRect: NSRect(x: panelX + 44, y: 756, width: 170, height: 26), xRadius: 13, yRadius: 13).fill()

// Folder rows.
let rowColors: [UInt32] = [0x32d74b, 0x98989d, 0xbf5af2, 0x0a84ff]
for (i, c) in rowColors.enumerated() {
    let y = 590 - CGFloat(i) * 86
    rgb(c).setStroke()
    let f = NSBezierPath(roundedRect: NSRect(x: panelX + 44, y: y, width: 52, height: 40), xRadius: 8, yRadius: 8)
    f.lineWidth = 7
    f.stroke()
    rgb(0xe8e9ea, 0.85).setFill()
    NSBezierPath(roundedRect: NSRect(x: panelX + 120, y: y + 8, width: CGFloat([190, 150, 170, 120][i]), height: 24),
                 xRadius: 12, yRadius: 12).fill()
}

// Pull grip left of the panel.
let grip = NSBezierPath(roundedRect: NSRect(x: panelX - 48, y: 370, width: 22, height: 150), xRadius: 11, yRadius: 11)
grip.lineWidth = 6
rgb(0xffffff, 0.18).setFill()
grip.fill()
rgb(0xffffff, 0.8).setStroke()
grip.stroke()

NSGraphicsContext.restoreGraphicsState()
let png = rep.representation(using: .png, properties: [:])!
try! png.write(to: URL(fileURLWithPath: out))
print("wrote \(out)")
