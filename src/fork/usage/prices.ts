import type { ModelPrices } from "../../features/usage/pricing.ts";

// Standard API rates per million tokens, including the offline fallback for models.dev.
// https://developers.openai.com/api/docs/pricing and https://platform.claude.com/docs/en/about-claude/pricing
function longContext(input: number, output: number, cacheRead: number): ModelPrices {
  return {
    input, output, cacheRead,
    above: { band: 3, prices: { input: 2 * input, output: 1.5 * output, cacheRead: 2 * cacheRead } },
  };
}

export const additionalPrices: Record<string, ModelPrices> = {
  "codex-auto-review": { input: 0, output: 0 },
  "gpt-5.3-codex": { input: 1.75, output: 14, cacheRead: 0.175 },
  "gpt-5.4": longContext(2.5, 15, 0.25),
  "gpt-5.4-mini": { input: 0.75, output: 4.5, cacheRead: 0.075 },
  "gpt-5.4-nano": { input: 0.2, output: 1.25, cacheRead: 0.02 },
  "gpt-5.4-pro": longContext(30, 180, 3),
  "gpt-5.5": longContext(5, 30, 0.5),
  "gpt-5.5-pro": longContext(30, 180, 3),
  "gpt-5.6": longContext(5, 30, 0.5),
  "gpt-5.6-sol": longContext(5, 30, 0.5),
  "gpt-5.6-terra": longContext(2, 12, 0.2),
  "gpt-5.6-luna": longContext(0.2, 1.2, 0.02),
  "gpt-6-astra": longContext(10, 50, 1),
  "gpt-6-sol": longContext(2, 10, 0.2),
  "gpt-6-luna": longContext(0.1, 0.5, 0.01),
  "gpt-6.1-sol": longContext(2, 10, 0.1),
  "gpt-6.1-terra": longContext(1, 5, 0.05),
  "gpt-6.2-sol": longContext(2, 10, 0.1),
  "gpt-6.2-astra": longContext(8, 40, 0.4),
  "gpt-6.3-astra": longContext(8, 40, 0.4),
  "claude-fable-5-2": { input: 8, output: 40, cacheRead: 0.2 },
  "claude-mythos-5-2": { input: 8, output: 40, cacheRead: 0.2 },
};

export interface PriceCatalog {
  updatedAt: number;
  prices: Record<string, ModelPrices>;
}
