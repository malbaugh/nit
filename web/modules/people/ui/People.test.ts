import { describe, expect, test } from "bun:test";
import { compactOwners, noExperts, noSuggestions, ownersLine } from "./People";

const experts = { people: [], lines: 0, commits: 0, folder: null, cut: false, slow: false };
const suggestions = { people: [], codeowners: null, files: 3, commits: 0, slow: false };

describe("who knows the code, in words", () => {
  test("a header names two owners and counts the rest", () => {
    expect(compactOwners(["@ada"])).toBe("@ada");
    expect(compactOwners(["@ada", "@acme/web"])).toBe("@ada, @acme/web");
    expect(compactOwners(["@ada", "@acme/web", "dev@acme.io", "@bob"])).toBe("@ada, @acme/web +2");
  });

  test("a file without owners says why: no file, no rule, or a rule that names no one", () => {
    expect(ownersLine({ file: null, rule: null, owners: [] })).toBe("No CODEOWNERS file.");
    expect(ownersLine({ file: ".github/CODEOWNERS", rule: null, owners: [] })).toBe(
      "No rule in .github/CODEOWNERS matches this file.",
    );
    expect(ownersLine({ file: "CODEOWNERS", rule: "/docs/", owners: [] })).toBe("Unowned: /docs/ names no one.");
    expect(ownersLine({ file: "CODEOWNERS", rule: "*", owners: ["@ada", "@bob"] })).toBe("@ada, @bob");
  });

  test("a file with nobody listed says whether git was slow, the file is new, or the lines have no history", () => {
    expect(noExperts({ ...experts, slow: true })).toBe("git took too long to read this file's history.");
    expect(noExperts({ ...experts, folder: "src/" })).toBe("New file, and no commits in src/ yet.");
    expect(noExperts({ ...experts, folder: "" })).toBe("New file, and no commits in the repository yet.");
    expect(noExperts(experts)).toBe("git has no history for these lines.");
  });

  test("a review with nobody to suggest says why and points at the file's own people", () => {
    expect(noSuggestions(suggestions)).toContain("No CODEOWNERS file");
    expect(noSuggestions({ ...suggestions, codeowners: "CODEOWNERS" })).toStartWith("Nobody but you");
    expect(noSuggestions({ ...suggestions, slow: true })).toStartWith("git took too long");
  });
});
