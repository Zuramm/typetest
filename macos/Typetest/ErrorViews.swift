import AppKit
import SwiftUI

/// An error to show in a sheet: what failed, and the original message.
struct ErrorReport: Identifiable {
    let id = UUID()
    var title: String
    var message: String
}

/// The error's message in a read-only code box, to read, select and copy (⌘A, ⌘C).
struct ErrorText: NSViewRepresentable {
    let message: String

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSTextView.scrollableTextView()
        scrollView.borderType = .bezelBorder
        let textView = scrollView.documentView as! NSTextView
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = false
        textView.textContainerInset = NSSize(width: 6, height: 6)
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        let textView = scrollView.documentView as! NSTextView
        guard textView.string != message else { return }
        textView.string = message
        textView.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize - 1, weight: .regular)
    }
}

/// The error's message with a Copy button.
struct ErrorDetails: View {
    let message: String

    var body: some View {
        VStack(alignment: .trailing, spacing: 8) {
            ErrorText(message: message)
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(message, forType: .string)
            }
        }
    }
}

struct ErrorSheet: View {
    let report: ErrorReport
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(report.title, systemImage: "exclamationmark.triangle.fill")
                .font(.headline)
                .symbolRenderingMode(.multicolor)
            ErrorDetails(message: report.message)
                .frame(minWidth: 460, idealWidth: 560, minHeight: 140, idealHeight: 220)
            HStack {
                Spacer()
                Button("OK") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
    }
}

extension View {
    /// Shows `report` in a sheet while it is set.
    func errorSheet(_ report: Binding<ErrorReport?>) -> some View {
        sheet(item: report) { ErrorSheet(report: $0) }
    }
}
