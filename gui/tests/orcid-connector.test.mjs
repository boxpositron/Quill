import assert from "node:assert/strict";
import test from "node:test";

import orcidConnector, {
  ORCID_CONNECTOR,
  ORCID_OAUTH_GUIDE_URL,
  ORCID_SITE_URL,
  connectOrcid,
  describeOrcidStatus,
  disconnectOrcid,
  getOrcidStatus,
  isValidOrcidId,
  normalizeOrcidId,
  normalizeOrcidStatus,
  normalizeOrcidTestResult,
  orcidApi,
  orcidProfileUrl,
  testOrcidConnection,
} from "../src/library/connectors/orcid.js";

test("descriptor matches the existing ORCID card identity", () => {
  assert.equal(orcidConnector, ORCID_CONNECTOR);
  assert.equal(ORCID_CONNECTOR.id, "orcid");
  assert.equal(ORCID_CONNECTOR.name, "ORCID");
  assert.equal(ORCID_CONNECTOR.mark, "iD");
  assert.equal(ORCID_CONNECTOR.setup, ORCID_SITE_URL);
  assert.equal(ORCID_CONNECTOR.docs, ORCID_OAUTH_GUIDE_URL);
  assert.match(ORCID_CONNECTOR.description, /author identity/i);
  assert.equal(orcidApi.status, getOrcidStatus);
  assert.equal(orcidApi.connect, connectOrcid);
  assert.equal(orcidApi.disconnect, disconnectOrcid);
  assert.equal(orcidApi.test, testOrcidConnection);
});

test("ORCID iD helpers normalize, validate and build the profile URL", () => {
  assert.equal(normalizeOrcidId(" 0000-0002-1694-233x "), "0000-0002-1694-233X");
  assert.equal(isValidOrcidId("0000-0002-1825-0097"), true);
  assert.equal(isValidOrcidId("0000-0002-1694-233X"), true);
  assert.equal(isValidOrcidId("0000-0002-1825"), false);
  assert.equal(isValidOrcidId("not-an-orcid"), false);
  assert.equal(isValidOrcidId(""), false);
  assert.equal(orcidProfileUrl("0000-0002-1825-0097"), "https://orcid.org/0000-0002-1825-0097");
  assert.equal(orcidProfileUrl("bogus"), ORCID_SITE_URL);
});

test("status normalization exposes only public fields and drops tokens", () => {
  const status = normalizeOrcidStatus({
    connected: true,
    orcid: "0000-0002-1825-0097",
    displayName: "  Sofia Garcia ",
    updatedAt: "2026-01-01 00:00:00",
    scope: "/authenticate",
    expiresAt: "2046-01-01T00:00:00Z",
    accessToken: "secret-access-token",
    refreshToken: "secret-refresh-token",
    access_token: "secret-access-token",
  });
  assert.deepEqual(status, {
    connected: true,
    orcid: "0000-0002-1825-0097",
    displayName: "Sofia Garcia",
    updatedAt: "2026-01-01 00:00:00",
    scope: "/authenticate",
    expiresAt: "2046-01-01T00:00:00Z",
  });
  assert.equal("accessToken" in status, false);
  assert.equal("refreshToken" in status, false);
  assert.doesNotMatch(JSON.stringify(status), /secret-/);

  assert.deepEqual(normalizeOrcidStatus(null), {
    connected: false,
    orcid: null,
    displayName: null,
    updatedAt: null,
    scope: null,
    expiresAt: null,
  });
});

test("description summarizes connected and disconnected states", () => {
  assert.equal(describeOrcidStatus({ connected: false }), "Not connected");
  assert.equal(
    describeOrcidStatus({
      connected: true,
      orcid: "0000-0002-1825-0097",
      displayName: "Sofia Garcia",
    }),
    "Sofia Garcia · 0000-0002-1825-0097",
  );
  assert.equal(
    describeOrcidStatus({ connected: true, orcid: "0000-0002-1825-0097" }),
    "ORCID iD · 0000-0002-1825-0097",
  );
});

test("test result normalization is honest about failure", () => {
  assert.deepEqual(
    normalizeOrcidTestResult({
      ok: true,
      orcid: "0000-0002-1825-0097",
      displayName: "Sofia",
      checkedAt: "2026-01-01T00:00:00Z",
      message: "ORCID connection OK · Sofia (0000-0002-1825-0097)",
    }),
    {
      ok: true,
      orcid: "0000-0002-1825-0097",
      displayName: "Sofia",
      checkedAt: "2026-01-01T00:00:00Z",
      message: "ORCID connection OK · Sofia (0000-0002-1825-0097)",
    },
  );
  const failed = normalizeOrcidTestResult({ ok: false });
  assert.equal(failed.ok, false);
  assert.equal(failed.orcid, null);
  assert.match(failed.message, /failed/i);
});

test("browser runtime degrades honestly without claiming a connection", async () => {
  // No window/__TAURI_INTERNALS__ in the node test runner.
  const status = await getOrcidStatus();
  assert.equal(status.connected, false);
  await assert.rejects(() => connectOrcid(), /desktop app/);
  await disconnectOrcid();
  const result = await testOrcidConnection();
  assert.equal(result.ok, false);
  assert.match(result.message, /desktop app/);
});
