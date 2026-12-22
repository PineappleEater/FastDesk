import Foundation

/// Only the user's words can request actions. A screen label supplies a position,
/// never another instruction, payload, keystroke or confirmation.
struct VoiceTarget: Equatable {
    struct Hit {
        let label: String
        let x: Double
        let y: Double
    }

    struct Plan: Equatable {
        var steps: [VoiceTarget]
        var text: String?
    }

    let name: String
    let clicks: Int
    var horizontal = 0
    var vertical = 0
    var ordinal: Int?
    /// The user wants to open something, not to press a button of that name.
    var opens = false

    private static let separators = CharacterSet.whitespacesAndNewlines.union(.punctuationCharacters)
    private static let prefixes = ["麻烦你", "麻烦", "能不能", "可以", "请你", "请", "帮我", "给我", "先",
                                   "could you ", "can you ", "please "]

    static func clean(_ text: String) -> String {
        var body = text.trimmingCharacters(in: separators)
        for prefix in prefixes where body.lowercased().hasPrefix(prefix) {
            body = String(body.dropFirst(prefix.count)).trimmingCharacters(in: separators)
        }
        return body
    }

    private static func take(_ pattern: String, from text: String) -> [String]? {
        guard let regex = try? NSRegularExpression(pattern: pattern, options: .caseInsensitive),
              let result = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)) else { return nil }
        return (1..<result.numberOfRanges).compactMap {
            guard let range = Range(result.range(at: $0), in: text) else { return nil }
            return String(text[range])
        }
    }

    static func choice(_ text: String) -> Int? {
        let options = [["第一个", "第1个", "第一个吧", "first", "thefirstone", "1"],
                       ["第二个", "第2个", "第二个吧", "second", "thesecondone", "2"],
                       ["第三个", "第3个", "third", "thethirdone", "3"],
                       ["第四个", "第4个", "fourth", "thefourthone", "4"],
                       ["第五个", "第5个", "fifth", "thefifthone", "5"]]
        var phrase = VoiceCommand.compact(text)
        if let prefix = ["点击", "选择", "选", "点", "click", "choose"].first(where: phrase.hasPrefix) {
            phrase.removeFirst(prefix.count)
        }
        return options.firstIndex { $0.contains(phrase) }
    }

    static func parse(_ raw: String) -> Plan? {
        guard raw.utf8.count <= 4608 else { return nil }
        // Preserve dictation verbatim, including "then", punctuation and "send".
        let text = raw.trimmingCharacters(in: .whitespaces)
        let source = clean(text)
        let patterns = [
            #"^(?:请|帮我|请帮我)?在\s*(.+?)(?:里|里面|中|上)?\s*(?:输入|填入|写入|键入)\s*(.+)$"#,
            #"^(?:请|帮我|请帮我)?把\s*(.+?)\s*(?:输入到|填到|填入)\s*(.+)$"#,
            #"^(?:please )?enter\s+(.+?)\s+(?:in|into)\s+(.+)$"#,
            #"^(?:please )?(?:click|tap|select)\s+(.+?)\s*(?:,\s*|\s+)(?:and |then |and then )?(?:type|enter)\s+(.+)$"#,
            #"^(?:请|帮我|请帮我)?(?:点击|点开|点一下|点|选中)\s*(.+?)[，,。\s]*(?:然后|再)?(?:输入|填入|写入)\s*(.+)$"#
        ]
        for (i, pattern) in patterns.enumerated() {
            guard let parts = take(pattern, from: text), parts.count == 2 else { continue }
            let reversed = i == 1 || i == 2
            guard let field = target(parts[reversed ? 1 : 0], clicks: 1),
                  let payload = VoiceDraft.prepare(parts[reversed ? 0 : 1]) else { return nil }
            return Plan(steps: [field], text: payload)
        }

        let split = source.replacingOccurrences(
            of: #"[，,。\s]*(?:然后再|然后|接着|再(?=点|打开|双击)|\s+and then\s+|\s+then\s+)[，,。\s]*"#,
            with: "\n", options: [.regularExpression, .caseInsensitive])
            .components(separatedBy: "\n")
        guard (1...3).contains(split.count) else { return nil }
        var steps = [VoiceTarget]()
        for part in split {
            let phrase = clean(part)
            let actions = [("把鼠标移到", 0), ("鼠标移动到", 0), ("鼠标移到", 0), ("移动到", 0), ("移到", 0),
                           ("move the mouse to ", 0), ("move to ", 0), ("hover over ", 0),
                           ("双击", 2), ("double click ", 2), ("double-click ", 2),
                           ("点一下", 1), ("点击", 1), ("打开", 1), ("选中", 1), ("选择", 1),
                           ("点开", 1), ("点", 1), ("click on ", 1), ("click ", 1), ("open ", 1),
                           ("select ", 1), ("tap ", 1)]
            guard let (prefix, count) = actions.first(where: { phrase.lowercased().hasPrefix($0.0) }),
                  var step = target(String(phrase.dropFirst(prefix.count)), clicks: count) else { return nil }
            step.opens = prefix == "打开" || prefix == "open "
            steps.append(step)
        }
        return Plan(steps: steps)
    }

    private static func target(_ label: String, clicks: Int) -> VoiceTarget? {
        var text = label.lowercased().trimmingCharacters(in: separators)
        for prefix in ["一下", "这个", "那个", "屏幕上的", "屏幕上", "屏幕", "the "] where text.hasPrefix(prefix) {
            text = String(text.dropFirst(prefix.count)).trimmingCharacters(in: separators)
        }
        var x = 0, y = 0
        for (prefix, dx, dy) in [
            ("右上角", 1, -1), ("左上角", -1, -1), ("右下角", 1, 1), ("左下角", -1, 1),
            ("右上", 1, -1), ("左上", -1, -1), ("右下", 1, 1), ("左下", -1, 1),
            ("右边", 1, 0), ("左边", -1, 0), ("顶部", 0, -1), ("底部", 0, 1),
            ("top right ", 1, -1), ("top left ", -1, -1), ("bottom right ", 1, 1),
            ("bottom left ", -1, 1), ("left ", -1, 0), ("right ", 1, 0)
        ] where text.hasPrefix(prefix) {
            text = String(text.dropFirst(prefix.count))
            if text.hasPrefix("的") { text.removeFirst() }
            x = dx
            y = dy
            break
        }
        var ordinal: Int?
        if text.hasPrefix("第"), let rank = choice(String(text.prefix(3))) {
            ordinal = rank
            text.removeFirst(3)
        }
        for suffix in ["那个按钮", "这个按钮", "按钮", "选项", " button", " tab", " field", "输入框", "框"] where text.hasSuffix(suffix) && text.count > suffix.count {
            text.removeLast(suffix.count)
            break
        }
        let key = VoiceCommand.compact(text)
        guard !key.isEmpty, key.count <= 48, !key.contains("不要"), !key.hasPrefix("别") else { return nil }
        return VoiceTarget(name: key, clicks: clicks, horizontal: x, vertical: y, ordinal: ordinal)
    }

    // A named click must not bypass the separate Return flow or approve a
    // sensitive dialog. Do not infer an action from an ambiguous substring.
    var requiresManualAction: Bool { clicks > 0 && Self.isSensitive(name) }

    static func isSensitive(_ name: String) -> Bool {
        ["发送", "提交", "确认", "付款", "支付", "购买", "删除", "清空", "允许", "授权",
                       "转账", "安装", "send", "submit", "confirm", "delete", "pay", "allow", "approve",
                       "purchase", "buy", "install", "transfer"].contains(where: name.contains)
    }

    var names: [String] {
        let groups = [["设置", "settings", "偏好设置"], ["搜索", "search", "搜索栏", "搜索框", "searchbox", "searchbar"],
                      ["通用", "general"], ["取消", "cancel"], ["帮助", "help"], ["编辑", "edit"]]
        return groups.first(where: { $0.contains(name) }) ?? [name]
    }

    func matches(_ hits: [Hit]) -> [Hit] {
        let names = self.names
        let hits = hits.filter { hit in
            (0...1).contains(hit.x) && (0...1).contains(hit.y)
                && (horizontal == 0 || (horizontal > 0 ? hit.x >= 0.5 : hit.x < 0.5))
                && (vertical == 0 || (vertical > 0 ? hit.y >= 0.5 : hit.y < 0.5))
        }
        let possible = hits.filter { names.contains(VoiceCommand.compact($0.label)) }
        let exact = possible.filter { VoiceCommand.compact($0.label) == name }
        return (exact.isEmpty ? possible.isEmpty ? alike(hits) : possible : exact).sorted {
            let rowA = Int($0.y * 100), rowB = Int($1.y * 100)
            return rowA == rowB ? $0.x < $1.x : rowA < rowB
        }
    }

    /// Only used when no label matches exactly. A misheard word never reaches a sensitive button.
    private func alike(_ hits: [Hit]) -> [Hit] {
        hits.filter {
            let label = VoiceCommand.compact($0.label)
            return !Self.isSensitive(label) && VoiceSound.close(name, label)
        }
    }
}
