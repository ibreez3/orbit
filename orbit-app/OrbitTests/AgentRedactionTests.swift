import AgentKit
import XCTest
@testable import Orbit

final class AgentRedactionTests: XCTestCase {
    func testBridgeRedactsSecretsAndCountsMatches() {
        let sample = """
        DATABASE_URL=postgres://admin:S3cr3tPass@10.0.0.5:5432/prod
        OPENAI_API_KEY=sk-proj-AbCdEf1234567890GhIjKlMnOpQr
        """
        let output = OrbitBridge.shared.redactText(sample)
        XCTAssertTrue(output.summary.redacted)
        XCTAssertEqual(output.summary.count, 2)
        XCTAssertFalse(output.text.contains("S3cr3tPass"))
        XCTAssertFalse(output.text.contains("sk-proj-"))
        XCTAssertTrue(output.text.contains("[REDACTED:URL_SECRET]"))
        XCTAssertTrue(output.text.contains("[REDACTED:API_TOKEN]"))
    }

    func testOpenAIServiceRespectsRedactionToggle() {
        let input = "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.supersecrettokenvalue"
        let redacted = OpenAIService.redactOutbound(input, enabled: true)
        XCTAssertEqual(redacted, "Authorization: Bearer [REDACTED:AUTH_TOKEN]")

        let raw = OpenAIService.redactOutbound(input, enabled: false)
        XCTAssertEqual(raw, input)
    }

    func testAuditEventEncodesAndDecodesRedactionCount() throws {
        let event = AgentAuditEvent(
            type: "agent.tool.call",
            tool: AgentToolName.exec,
            result: "completed",
            redactionCount: 3
        )
        let data = try JSONEncoder().encode(event)
        let decoded = try JSONDecoder().decode(AgentAuditEvent.self, from: data)
        XCTAssertEqual(decoded.redactionCount, 3)
    }
}
