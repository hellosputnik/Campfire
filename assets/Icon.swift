import AppKit

// Render the same fire as the header with room for the rotated log ends.
let source = try String(contentsOfFile: "assets/campfire.svg", encoding: .utf8)
let fire = NSImage(data: Data(source.replacingOccurrences(
    of: "viewBox=\"0 0 128 128\"", with: "viewBox=\"-6 -2 140 140\""
).utf8))!
fire.cacheMode = .never
let folder = URL(fileURLWithPath: CommandLine.arguments[1])
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)

func color(_ hex: Int, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16) / 255,
            green: CGFloat((hex >> 8) & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha)
}

// A continuous curve keeps the corners soft where they meet the straight edges.
func tile() -> NSBezierPath {
    let path = NSBezierPath()
    path.move(to: NSPoint(x: 512, y: 100))
    for quarter in 0..<4 {
        func point(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
            var p = NSPoint(x: x, y: y)
            for _ in 0..<quarter { p = NSPoint(x: 1024 - p.y, y: p.x) }
            return p
        }
        path.line(to: point(622, 100))
        path.curve(to: point(868, 156), controlPoint1: point(759, 100), controlPoint2: point(823, 111))
        path.curve(to: point(924, 402), controlPoint1: point(913, 201), controlPoint2: point(924, 265))
        path.line(to: point(924, 512))
    }
    path.close()
    return path
}

func pine(x: CGFloat, y: CGFloat, height: CGFloat, tone: NSColor) {
    let p = NSBezierPath()
    p.move(to: NSPoint(x: x, y: y + height))
    for side: CGFloat in [1, -1] {
        let edge: [(CGFloat, CGFloat)] = [(0.105,0.65),(0.052,0.68),(0.16,0.39),
                                            (0.085,0.43),(0.22,0.10),(0.03,0.14),(0.03,0)]
        for (dx, dy) in side == 1 ? edge : edge.reversed() {
            p.line(to: NSPoint(x: x + side * dx * height, y: y + dy * height))
        }
    }
    p.close()
    tone.setFill()
    p.fill()
}

func drawIcon(_ width: Int) {
    let shape = tile()
    shape.addClip()
    NSGradient(colors: [color(0x12151c),color(0x222032),color(0x285455),color(0x112832)])!
        .draw(in: shape, angle: 90)
    let ctx = NSGraphicsContext.current!.cgContext
    let light = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB),
        colors: [color(0xffad40).cgColor, color(0xef5d18, 0.72).cgColor,
                 color(0xf64d12, 0).cgColor] as CFArray, locations: [0, 0.5, 1])!
    let center = CGPoint(x: 508, y: 498)
    ctx.drawRadialGradient(light, startCenter: center, startRadius: 0,
                           endCenter: center, endRadius: 454, options: [])
    if width >= 64 {
        for (x,h): (CGFloat,CGFloat) in [(105,375),(222,307),(289,395),(774,364),(919,427)] {
            pine(x: x, y: 226, height: h, tone: color(0x0d1e27,0.46))
        }
        for (x,h): (CGFloat,CGFloat) in [(154,505),(238,381),(806,448),(892,537)] {
            pine(x: x, y: 115, height: h, tone: color(0x101823,0.88))
        }
    }
    // Let the foreground absorb the tree trunks and the base of the light.
    let ground = NSGradient(starting: color(0x11131d), ending: color(0x11131d, 0))!
    ground.draw(from: NSPoint(x: 512, y: 140), to: NSPoint(x: 512, y: 335), options: .drawsBeforeStartingLocation)
    color(0xb9e0d9,0.28).setStroke()
    shape.lineWidth = 9
    shape.stroke()
    let small = width <= 32
    let size: CGFloat = small ? 800 : 736
    ctx.interpolationQuality = .high
    fire.draw(in: NSRect(x: 512 - size/2, y: 512 - size/2, width: size, height: size))
}

for size in [16, 32, 128, 256, 512] {
    for scale in 1...2 {
        let width = size * scale
        let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: width,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: image)
        let factor = CGFloat(width) / 1024
        NSGraphicsContext.current!.cgContext.scaleBy(x: factor, y: factor)
        drawIcon(width)
        NSGraphicsContext.restoreGraphicsState()
        let suffix = scale == 2 ? "@2x" : ""
        let file = folder.appendingPathComponent("icon_\(size)x\(size)\(suffix).png")
        try image.representation(using: .png, properties: [:])!.write(to: file)
    }
}
