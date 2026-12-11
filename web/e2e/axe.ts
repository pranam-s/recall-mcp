import { expect, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";

/**
 * Scan the current page state with axe (WCAG 2a/2aa and 2.1a/2.1aa) and
 * assert zero violations. Callers must wait for async surfaces to render
 * first, so the scan covers the loaded state they intend to check.
 */
export async function expectAxeClean(page: Page) {
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .analyze();
  expect(
    results.violations.map((v) => `${v.id} (${v.nodes.length} nodes)`),
    JSON.stringify(results.violations, null, 2),
  ).toEqual([]);
  return results;
}
