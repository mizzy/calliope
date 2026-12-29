import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

struct IconError: Error, CustomStringConvertible {
    let description: String
}

let symbolSize: CGFloat = 16

func drawSymbol(in context: CGContext, color: CGColor) {
    context.saveGState()
    defer { context.restoreGState() }

    // y軸が下向きの図案を、CoreGraphicsの上向きの座標に変換する。
    context.translateBy(x: 0, y: symbolSize)
    context.scaleBy(x: 1, y: -1)
    context.setStrokeColor(color)
    context.setFillColor(color)
    context.setLineCap(.round)
    context.setLineJoin(.round)

    context.setLineWidth(2)
    context.move(to: CGPoint(x: 2, y: 14))
    context.addLine(to: CGPoint(x: 14, y: 14))
    context.strokePath()

    context.setLineWidth(2.8)
    context.move(to: CGPoint(x: 12.6, y: 2.4))
    context.addLine(to: CGPoint(x: 8.3, y: 6.7))
    context.strokePath()

    context.setLineWidth(0.5)
    context.move(to: CGPoint(x: 7.71, y: 8.91))
    context.addLine(to: CGPoint(x: 6.09, y: 7.29))
    context.addLine(to: CGPoint(x: 4.0, y: 11.0))
    context.closePath()
    context.drawPath(using: .fillStroke)
}

func writeMenuIcon(to url: URL) throws {
    var mediaBox = CGRect(x: 0, y: 0, width: symbolSize, height: symbolSize)
    guard let context = CGContext(url as CFURL, mediaBox: &mediaBox, nil) else {
        throw IconError(description: "MenuIcon.pdfを作成できません。")
    }
    context.beginPDFPage(nil)
    drawSymbol(in: context, color: CGColor(gray: 0, alpha: 1))
    context.endPDFPage()
    context.closePDF()
}

func writeAppIcon(pixelSize: Int, to url: URL) throws {
    guard let colorSpace = CGColorSpace(name: CGColorSpace.sRGB),
        let context = CGContext(
            data: nil, width: pixelSize, height: pixelSize,
            bitsPerComponent: 8, bytesPerRow: 0, space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ),
        let gradient = CGGradient(
            colorsSpace: colorSpace,
            colors: [
                CGColor(srgbRed: 0x2a / 255.0, green: 0x8a / 255.0, blue: 0x72 / 255.0, alpha: 1),
                CGColor(srgbRed: 0x1f / 255.0, green: 0x6f / 255.0, blue: 0x5c / 255.0, alpha: 1),
            ] as CFArray,
            locations: [0, 1]
        )
    else {
        throw IconError(description: "アプリアイコンの描画領域を作成できません。")
    }

    context.clear(CGRect(x: 0, y: 0, width: pixelSize, height: pixelSize))
    let canvasSize: CGFloat = 1024
    let scale = CGFloat(pixelSize) / canvasSize
    context.scaleBy(x: scale, y: scale)

    let plate = CGRect(x: 100, y: 100, width: 824, height: 824)
    context.saveGState()
    context.addPath(CGPath(
        roundedRect: plate,
        cornerWidth: 185, cornerHeight: 185, transform: nil
    ))
    context.clip()
    context.drawLinearGradient(
        gradient,
        start: CGPoint(x: plate.midX, y: plate.maxY),
        end: CGPoint(x: plate.midX, y: plate.minY), options: []
    )
    context.restoreGState()

    let symbolWidth: CGFloat = 512
    let inset = (canvasSize - symbolWidth) / 2
    // 小さいサイズで下線を画素の行に合わせ、見た目の重心も中央に寄せるため、図案を1升上にずらす。
    context.translateBy(x: inset, y: inset)
    context.scaleBy(x: symbolWidth / symbolSize, y: symbolWidth / symbolSize)
    context.translateBy(x: 0, y: 1)
    drawSymbol(
        in: context,
        color: CGColor(srgbRed: 0xf4 / 255.0, green: 0xf1 / 255.0, blue: 0xe6 / 255.0, alpha: 1)
    )

    guard let image = context.makeImage(),
        let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else {
        throw IconError(description: "\(url.lastPathComponent)を作成できません。")
    }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else {
        throw IconError(description: "\(url.lastPathComponent)を書き出せません。")
    }
}

do {
    guard CommandLine.arguments.count == 2 else {
        throw IconError(description: "使い方：swift scripts/make-icons.swift <出力先のディレクトリ>")
    }
    let fileManager = FileManager.default
    let outputDirectory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)

    let temporaryDirectory = fileManager.temporaryDirectory
        .appendingPathComponent("calliope-icons-\(UUID().uuidString)", isDirectory: true)
    let iconset = temporaryDirectory.appendingPathComponent("AppIcon.iconset", isDirectory: true)
    try fileManager.createDirectory(at: iconset, withIntermediateDirectories: true)
    defer { try? fileManager.removeItem(at: temporaryDirectory) }

    try writeMenuIcon(to: outputDirectory.appendingPathComponent("MenuIcon.pdf"))
    for pointSize in [16, 32, 128, 256, 512] {
        for scale in 1...2 {
            let suffix = scale == 2 ? "@2x" : ""
            let fileName = "icon_\(pointSize)x\(pointSize)\(suffix).png"
            try writeAppIcon(pixelSize: pointSize * scale, to: iconset.appendingPathComponent(fileName))
        }
    }

    let iconutil = Process()
    iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
    iconutil.arguments = [
        "-c", "icns", "-o", outputDirectory.appendingPathComponent("AppIcon.icns").path, iconset.path,
    ]
    try iconutil.run()
    iconutil.waitUntilExit()
    guard iconutil.terminationStatus == 0 else {
        throw IconError(description: "iconutilによるAppIcon.icnsの生成に失敗しました。")
    }
} catch {
    FileHandle.standardError.write(Data("\(error)\n".utf8))
    exit(EXIT_FAILURE)
}
