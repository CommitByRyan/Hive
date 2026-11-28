import type { ModelCapability, ModelPricing } from "../../data";

function pricing(input?: number, output?: number): ModelPricing {
  return { input, output };
}

function model(
  id: string,
  display_name: string,
  context_length: number,
  max_output_tokens: number,
  reasoning_levels: string[],
  pricingValue: ModelPricing | null,
): ModelCapability {
  return {
    id,
    display_name,
    owned_by: "workbuddy",
    tool_call: true,
    reasoning: true,
    context_length,
    max_output_tokens,
    reasoning_levels,
    supported_parameters: ["tools", "tool_choice", "reasoning"],
    pricing: pricingValue,
    kind: null,
  };
}

export const settingsModels: ModelCapability[] = [
  model("auto/hy4flash-free", "Hy4 flash", 960_000, 64_000, ["high"], pricing(0, 0)),
  model(
    "auto/deepseek-v4.1-flash",
    "DeepSeek V4.1 Flash",
    1_000_000,
    128_000,
    ["none", "low", "high", "max"],
    null,
  ),
  model(
    "auto/glm-5.3",
    "GLM-5.3",
    1_000_000,
    64_000,
    ["low", "high", "max"],
    pricing(0.00000119516, 0.00000418306),
  ),
  model(
    "auto/glm-5.3-flash",
    "GLM-5.3-Flash",
    1_000_000,
    131_072,
    ["low", "high", "max"],
    pricing(0.00000011952, 0.00000041831),
  ),
  model(
    "auto/minimax-m3.1-flash",
    "MiniMax-M3.1-Flash",
    1_000_000,
    128_000,
    ["low", "medium", "high", "xhigh", "max"],
    pricing(0.00000015, 0.0000006),
  ),
  model(
    "auto/kimi-k3.1-pro",
    "Kimi K3.1 Pro",
    1_000_000,
    32_000,
    ["low", "high", "max"],
    pricing(0.000002, 0.00001),
  ),
  model(
    "auto/deepseek-v4-pro",
    "DeepSeek V4 Pro",
    1_000_000,
    128_000,
    ["none", "high", "xhigh"],
    pricing(0.00000066, 0.00000198),
  ),
  model(
    "auto/mimo-v2.6-pro",
    "MiMo-V2.6-Pro",
    1_000_000,
    128_000,
    ["low", "high", "max"],
    pricing(0.000000435, 0.00000087),
  ),
  model(
    "auto/gemini-3.8-flash",
    "Gemini 3.8 Flash",
    1_000_000,
    65_536,
    ["low", "medium", "high"],
    pricing(0.00000075, 0.00000375),
  ),
  model(
    "workbuddy/deepseek-v4-pro",
    "DeepSeek-V4-Pro",
    1_000_000,
    128_000,
    ["none", "high", "xhigh"],
    null,
  ),
  model(
    "workbuddy-ai/gpt-6.2-sol",
    "GPT-6.2-Sol",
    1_000_000,
    128_000,
    ["low", "high", "max"],
    null,
  ),
  model(
    "qoder-cn/hmodel",
    "HungerG",
    1_000_000,
    128_000,
    ["low", "high", "max"],
    pricing(0, 0),
  ),
];
