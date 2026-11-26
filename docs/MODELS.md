# Models

Research for phases 6 to 8, as of November 2026. Facts drawn from web sources are cited; anything not confirmed by a source is marked as unverified.

**Decision (maintainer, 2026-11-25): Peleda runs no language model of its own.** Summaries come from platform models built into the OS, or from an endpoint the person connects themselves through one universal scheme (`model-remote`: OpenAI-compatible or Anthropic-compatible, own server or external provider). No weights are chosen, shipped or downloaded by Peleda; Apple's Private Cloud Compute is not used.

## Constraints that shape the choice

- **Languages.** The maintainer and many users write in Russian. A summarizer that supports only English is not a default for them.
- **Context.** A message plus instructions must fit the model's window. Mail bodies are long; the redacted input drops quotes and footers (PRIVACY), which helps.
- **Where pushes are summarized.** iOS notification service extensions run with a hard memory limit reported around 24 MB and about 30 s ([Apple Developer Forums](https://developer.apple.com/forums/thread/757930), [forum thread](https://developer.apple.com/forums/thread/64634); not an official document). No language model fits there, so a summary inside a push must be made before sending, on the node, or not at all.

## Platform on-device models

| Platform | API | Facts | Fit |
| --- | --- | --- | --- |
| Apple (iOS, iPadOS, macOS with Apple Intelligence) | Foundation Models framework, `SystemLanguageModel` | on-device model with a 4,096-token context per session, including instructions, prompt and output ([TN3193](https://developer.apple.com/tutorials/data/documentation/technotes/tn3193-managing-the-on-device-foundation-model-s-context-window.md)); summarization and entity extraction listed among its strengths, Private Cloud Compute offered for larger context ([framework docs](https://developer.apple.com/documentation/foundationmodels.md)); built-in guardrails on input and output, level selectable through `SystemLanguageModel.Guardrails` ([safety docs](https://developer.apple.com/tutorials/data/documentation/foundationmodels/improving-the-safety-of-generative-model-output.md)); developers report guardrails sometimes return no usable response ([forum](https://developer.apple.com/forums/thread/833726)) | good default on Apple devices: no weights to ship, nothing leaves the device. Needs Swift; lives in `app` as `summary-apple`. Guardrail refusals map to `SummaryError::Refused`. Language coverage for Russian to verify in the phase 7 spike |
| Android | ML Kit GenAI Summarization API (Gemini Nano through AICore) | summarizes articles or conversations into 1 to 3 bullets; English, Japanese and Korean only; input under 4,000 tokens; device support limited (Pixel 10 family on nano-v3 and a list of other devices), checked at run time with `checkFeatureStatus()` ([ML Kit Summarization](https://developers.google.com/ml-kit/genai/summarization/android), [ML Kit GenAI overview](https://developers.google.com/ml-kit/genai), [Android Developers Blog](https://android-developers.googleblog.com/2025/05/on-device-gen-ai-apis-ml-kit-gemini-nano.html)) | useful where available, but no Russian; `summary-mlkit` in `app` declares its languages, and the host falls back to the node or extractive summaries |
| Windows | Windows AI APIs, Phi Silica `TextSummarizer` | text summarization built in ([Phi Silica](https://learn.microsoft.com/windows/ai/apis/phi-silica)); developer docs require a Copilot+ PC with an NPU ([comparison](https://learn.microsoft.com/windows/ai/windows-ai-comparison)), while the transparency note says it now also runs on non-Copilot+ PCs on the GPU with recent NVIDIA drivers ([transparency note](https://learn.microsoft.com/en-us/Windows/ai/apis/phi-silica-transparency-note)); a Limited Access Feature, not available in China | optional, `summary-windows` in `app`; availability checked at run time |
| Linux desktop | none built into the OS | | an endpoint the person connects (`model-remote`) |

## Endpoints the person connects

`model-remote` covers every case with one configuration (`crates/model-remote/docs/README.md`): protocol (`OpenAiChat` or `AnthropicMessages`), exact URL, model name, an optional credential stored in the host's vault, context size, languages, and whether the endpoint is the person's own (`OwnServer`) or someone else's (`External { provider }`, `https` only, consent per account and provider).

- Own server: anything that speaks the OpenAI chat completions API (llama-server from llama.cpp, Ollama, vLLM, LM Studio and similar) or the Anthropic messages API, on the person's machine, network or server node. Which model they run, and its license, is their choice.
- External: any hosted provider with one of the two APIs. Peleda curates no provider list; the consent dialog names the provider and the URL the person entered.
- For reference only, should someone ask what to run: small open models such as Qwen3 0.6B to 4B are Apache 2.0 ([Qwen3 blog](https://qwenlm.github.io/blog/qwen3/), [technical report](https://arxiv.org/html/2505.09388v1)); Gemma and Llama come with their own terms ([Gemma Terms](https://ai.google.dev/gemma/terms), [TechCrunch on model licenses](https://techcrunch.com/?p=2980685)).

## Prompt injection

- Simon Willison's Dual LLM pattern separates a privileged model from a quarantined model that reads untrusted content and has no tools; it limits damage but does not remove injection ([Simon Willison on CaMeL](https://simonwillison.net/2025/Apr/11/camel/)).
- CaMeL (Google DeepMind) separates control flow from data flow: the trusted request decides the program, untrusted data cannot change it, and capabilities on values restrict where data flows; 67% of AgentDojo tasks solved with provable security ([arXiv 2503.18813](https://arxiv.org/abs/2503.18813)).
- Design patterns for securing LLM agents against prompt injection catalogue similar constraints ([arXiv 2506.08837](https://arxiv.org/pdf/2506.08837)).
- Spotlighting (delimiting, datamarking, encoding) cut indirect injection success from over 50% to under 2% in Microsoft's own experiments with GPT models; delimiting alone is not recommended, randomized markers are ([arXiv 2403.14720](https://arxiv.org/abs/2403.14720)); it is now part of Azure Prompt Shields ([MSRC blog](https://www.microsoft.com/msrc/blog/2025/07/how-microsoft-defends-against-indirect-prompt-injection-attacks)).
- OWASP's 2025 LLM Top 10 puts prompt injection first and recommends layered defenses: separating instructions from content, least privilege, treating output as untrusted; system-prompt restrictions alone can be bypassed (secondary summaries: [HackerOne](https://www.hackerone.com/ai/owasp-top-10-llms-2025), [Trend Micro](https://www.trendmicro.com/en_us/what-is/ai/owasp-top-10.html)).

How this repository applies them: the summarizer is a quarantined model with no capabilities; its output never reaches control flow (CaMeL's principle, in the simplest form: our "program" has no step that consumes model output); spotlighting with random datamarks as a soft layer; grounding checks on output as the hard layer (SECURITY T4).

## Product precedent

Apple disabled notification summaries for news and entertainment apps in iOS 18.3 betas in January 2025 after summaries produced false headlines, and marked remaining summaries in italics with a warning that they may contain errors ([TechCrunch](https://techcrunch.com/2025/01/16/apple-pauses-ai-notification-summaries-for-news-after-generating-false-alerts), [Engadget](https://www.engadget.com/ai/apple-pauses-ai-notification-summaries-of-news-alerts-in-latest-ios-beta-195900023.html)). Peleda's rules follow from this: summaries are secondary to sender and subject, labelled, off by default, and grounded.
