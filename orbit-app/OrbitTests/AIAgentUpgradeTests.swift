import XCTest
@testable import Orbit

final class AIAgentUpgradeTests: XCTestCase {
    func testMarkdownParserParsesHeadingsTablesAndMultilineCodeBlocks() {
        let md = """
        ## 141 环境压力评估

        | 指标 | 数值 | 判断 |
        | --- | :---: | ---: |
        | 负载 | 2.60 / 7.30 | 5~15 分钟偏高 |
        | 内存 | 15Gi | 健康 |

        ```bash
        # 需要 root
        if command -v pidstat >/dev/null 2>&1; then
            pidstat -d 5 3 | head -n 20
        fi
        ```
        """

        let blocks = AIMarkdownParser.parseBlocks(md)
        XCTAssertEqual(blocks.count, 3)

        if case .heading(_, let level, let title) = blocks[0] {
            XCTAssertEqual(level, 2)
            XCTAssertEqual(title, "141 环境压力评估")
        } else {
            XCTFail("Expected heading block")
        }

        if case .table(_, let headers, let alignments, let rows) = blocks[1] {
            XCTAssertEqual(headers, ["指标", "数值", "判断"])
            XCTAssertEqual(alignments, [.leading, .center, .trailing])
            XCTAssertEqual(rows.count, 2)
            XCTAssertEqual(rows[0][2], "5~15 分钟偏高")
        } else {
            XCTFail("Expected table block")
        }

        if case .codeBlock(_, let language, let code, let isClosed) = blocks[2] {
            XCTAssertEqual(language, "bash")
            XCTAssertTrue(isClosed)
            XCTAssertTrue(code.contains("\nif command -v pidstat"))
            XCTAssertTrue(code.contains("    pidstat -d 5 3 | head -n 20"))
        } else {
            XCTFail("Expected code block")
        }
    }

    func testMarkdownParserHandlesUnclosedStreamingCodeFence() {
        let partial = "正在生成脚本：\n```bash\nuptime\nfree -h"
        let blocks = AIMarkdownParser.parseBlocks(partial)
        XCTAssertEqual(blocks.count, 2)
        if case .codeBlock(_, let language, let code, let isClosed) = blocks[1] {
            XCTAssertEqual(language, "bash")
            XCTAssertFalse(isClosed)
            XCTAssertEqual(code, "uptime\nfree -h")
        } else {
            XCTFail("Expected streaming code block")
        }
    }

    func testInlineParserPreservesSingleTildeAndGlobWildcard() {
        let prose = "IO 压力 0.01~0.02，过去 5~15 分钟内 /proc/[0-9]* 存在波动，~~旧结论~~ 已过时"
        let attr = AIMarkdownParser.parseInline(prose)
        let rendered = String(attr.characters)
        XCTAssertTrue(rendered.contains("0.01~0.02"))
        XCTAssertTrue(rendered.contains("5~15"))
        XCTAssertTrue(rendered.contains("/proc/[0-9]*"))
        XCTAssertTrue(rendered.contains("旧结论"))

        var struckTexts: [String] = []
        for run in attr.runs {
            if run.strikethroughStyle == .single {
                struckTexts.append(String(attr[run.range].characters))
            }
        }
        XCTAssertEqual(struckTexts, ["旧结论"])
    }

    func testCommandSafetyClassifiesReadOnlyVsApprovalVsHighRisk() {
        let diag = """
        echo "=== 负载 ==="; uptime; cat /proc/loadavg
        free -h; df -hT | grep -Ev 'tmpfs|udev'
        cat /proc/pressure/cpu /proc/pressure/io 2>/dev/null
        """
        XCTAssertTrue(AppState.CommandSafety.classify(command: diag).isSafeReadOnly)

        let sudoCmd = """
        # 需要 root
        sudo iotop -oPa -n 3 -d 5
        """
        XCTAssertTrue(AppState.CommandSafety.classify(command: sudoCmd).isHighRisk)
        XCTAssertEqual(AppState.CommandSafety.stripCommentsAndEmptyLines(sudoCmd), "sudo iotop -oPa -n 3 -d 5")

        let writeRedirect = "echo test > /etc/hosts"
        XCTAssertTrue(AppState.CommandSafety.classify(command: writeRedirect).isHighRisk)

        let mutation = "mkdir -p /tmp/orbit-check"
        XCTAssertFalse(AppState.CommandSafety.classify(command: mutation).isSafeReadOnly)
    }

    func testBuildAPIMessagesSerializesStructuredTurnWithoutDuplication() {
        let step1 = AIAgentCommandStep(
            id: "s1",
            command: "uptime",
            status: .succeeded,
            output: "load average: 1.20, 0.90, 0.70",
            exitCode: 0,
            durationMs: 120
        )
        let turn = AIChatMessage(
            id: "m2",
            role: "assistant",
            content: "先看负载",
            timestamp: Date(),
            steps: [
                .text(id: "t1", content: "先看负载"),
                .command(step1),
                .text(id: "t2", content: "当前负载正常。")
            ]
        )
        let user = AIChatMessage(id: "m1", role: "user", content: "看下负载", timestamp: Date())

        let api = OpenAIService.buildAPIMessages(from: [user, turn], systemPrompt: "SYS", redactEnabled: false)
        XCTAssertEqual(api.count, 5)
        XCTAssertEqual(api[0]["role"], "system")
        XCTAssertEqual(api[1]["role"], "user")
        XCTAssertEqual(api[2]["role"], "assistant")
        XCTAssertTrue(api[2]["content"]?.contains("```execute\nuptime\n```") == true)
        XCTAssertEqual(api[3]["role"], "user")
        XCTAssertTrue(api[3]["content"]?.contains("load average: 1.20") == true)
        XCTAssertEqual(api[4]["role"], "assistant")
        XCTAssertEqual(api[4]["content"], "当前负载正常。")
    }

    func testAIConfigDecodesLegacyPayloadWithDefaultPolicy() throws {
        let legacyJSON = #"{"endpoint":"https://api.openai.com/v1","apiKey":"sk-test","model":"gpt-4o","enabled":true}"#
        let decoded = try JSONDecoder().decode(AIConfig.self, from: Data(legacyJSON.utf8))
        XCTAssertEqual(decoded.executionPolicy, .autoApproveSafe)
    }
}
