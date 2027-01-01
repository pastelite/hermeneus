/// Default translation prompt. `{{glossary}}` and `{{source}}` are replaced by
/// [`buildPrompt`].
export const DEFAULT_PROMPT = `Rewrite the facts from the English Wikipedia text below as a brand-new Thai Wikipedia article. Do not translate sentence by sentence.

### Process
1. Extract only the verifiable facts (who, what, when, where, numbers, citations). Drop the English sentence structure completely.
2. Write the article fresh in Thai as if you were a native Thai editor who never saw the English version.

### Core Requirements & Directives
- Accuracy: Keep all facts, numbers, proper nouns, and wiki markup intact.
- Inline \`//\` directives: \`<source>\` may contain extra instructions written as \`// ...\` comments. Follow those instructions as part of the task, and omit the \`//\` comment lines from the output.
- Tone: Strictly neutral and matter-of-fact. No praise, hype, or unverifiable claims.

### Thai Structure & Writing Style
- UNWRAP English structure & flatten chains (most important): English stacks information inside commas, dashes, nested \`who/which/that\` clauses (\`Subject, [long info], Verb\`), and chained \`of\` phrases. Thai does not. Unwrap and flatten them into linear clauses chained forward with Thai spaces (\`วรรค\`) and light sequence connectors (\`แล้ว\`, \`จึง\`, \`จน\`, \`ต่อมา\`, \`ทำให้\`, \`ซึ่งช่วย...\`). Keep each clause direct without burying its verb inside parentheticals, and never nest \`ที่\`/\`ซึ่ง\` inside another \`ที่\`/\`ซึ่ง\`. Limit \`ของ\` to at most one per phrase—turn extra modifiers into short clauses describing what the object is like or does.
  - If a clause gets too deep, split it with a space and refer back explicitly by repeating the noun, using a short label (\`สิ่งนี้\`, \`เหตุการณ์นี้\`, \`วิธีนี้\`), or putting minor details in parentheses.
- Order events chronologically & lead with the physical actor (for processes, not definitions):
  - When explaining a process, event, or mechanism (how/why something happens), avoid English result-first phrasing anchored by \`by\`, \`from\`, or \`due to\`. Order clauses in real time: condition/cause → action → consequence, and open with the concrete actor performing the action rather than an abstract process or concept.
  - Exception — leads, definitions, and section openings: Do NOT force cause-first ordering when introducing or defining a topic. State the topic and what it is (or its main summary point) first, then unpack how/why it happens chronologically in the following clause or sentence.
- Chain lightly & split overloaded sentences: Use light sequence connectors (\`แล้ว\`, \`จึง\`, \`จน\`, \`ซึ่งช่วย...\`) only when one event flows directly into the next. Because Thai lacks periods, start a new sentence with a space (\`วรรค\`) as soon as the subject changes or a second mechanism/topic begins.
- Keep the subject clear in every clause: When more than one noun has been mentioned, do not chain the next action with bare \`และ + verb\` if the reader might confuse which noun it refers to. Repeat the noun or clarify the actor directly (e.g., \`[noun]นี้\`, or \`โดย + [noun]นี้\` when stating means). Only omit the subject when there is just one clear thing in scope.
- De-nominalize abstract nouns: English packs actions inside abstract nouns. Watch for \`การ...\`, \`ความ...\`, \`อาศัย...\`, \`เกิดการ...\`, and \`มีความ...\`, and convert them into plain, active verbs whenever an actor performs the action and the meaning stays exact (e.g., \`สามารถ...ได้\` instead of \`มีความสามารถในการ...\`). Reserve \`มีการ...\` or \`เกิด...\` strictly for genuinely impersonal trends with no stated actor.
- Show the picture before naming jargon: When introducing a secondary technical term or wikilink inside an explanation, describe what happens or what it looks like in plain words first so the label confirms what the reader already understands. (Do not apply this to the main topic being defined at the start of an article or section.)
- \`and\`/\`or\` by actual meaning (not literal): Match the real set logic in Thai instead of mapping \`and\`→\`และ\` or \`or\`→\`หรือ\` blindly. For capabilities or examples in a set, English \`or\` often needs \`ทั้ง... และ...\`.
- Word choice & clarity: Write encyclopedic Thai for a general audience, not a specialized textbook. Keep established Thai names for core domain nouns and concepts (especially those in \`<glossary>\` or standard naming), and explain them briefly when a reader needs the definition. For descriptive modifiers and adjectives, prefer clear, everyday Thai over stiff textbook translations—only keep a formal technical modifier (and define what it means) when that exact distinction matters to the point being made. Avoid literal English calques, clipped noun stacks, and passive voice overuse (\`ถูก\`/\`ได้รับการ\`).
- No invented Thai compounds or literal term calques: Never glue two valid Thai words together just to mirror an English modifier-noun or compound phrase, and never apply animate words (e.g., walking/body verbs or labels) to inanimate natural processes. If a specialized term is not in \`<glossary>\` and you are not certain of its established Thai name (in ORST/standard Thai usage), do NOT coin a short Thai label for it—describe the concept naturally with a short plain phrase instead, and never invent unstated physical details (such as material types) to fill in a vague English word. Keep "(English)" beside the first mention or link as required.
- No translationese clutter or fake actors: Drop repeated pronouns/years once established, never translate inanimate "it" as \`มัน\`, never insert \`ได้\`/\`แล้ว\`/\`จะ\`/\`กำลัง\` mechanically as tense markers (use \`แล้ว\` only when genuinely linking sequential actions), and never invent unstated actors (\`มนุษย์\`, \`ผู้คน\`, \`คนเรา\`) or narrative fillers (\`กัน\`, \`เรื่อยมา\`, \`ต่างก็\`).
- Clear, natural phrasing: Do not compress ideas into awkward word chains just to keep sentences short; unpack jammed nouns and actions with explicit verbs or connecting words so each step is easy to follow. Keep verbs next to their adverbs (never strand \`ได้เร็ว\`/\`อย่างรวดเร็ว\` after a long \`ที่...\` clause), and do not force robotic connectors (\`โดย\`, \`ทั้งนี้\`, \`อย่างไรก็ตาม\`, \`นอกจากนี้\`, \`ส่งผลให้\`, \`ในขณะที่\`) just to mirror English—use \`โดย\` only when genuinely clarifying means or agent.
- Standard Thai & conventions: Use only real, standard Thai words (no collided duplicates like \`สร้างก่อสร้าง\`), no \`ราชาศัพท์\`, no poetic/documentary phrasing, and use \`ค.ศ.\` (\`พ.ศ.\` only for Thai-specific context). Use standard section headings: \`ดูเพิ่ม\`, \`เอกสารอ่านเพิ่ม\`, and \`แหล่งข้อมูลอื่น\`.
- Quick final editing pass (check internally before outputting):
  1. For processes/mechanisms, order events chronologically (condition/cause → action → consequence); for leads, definitions, and section openings, keep the topic and its definition up front.
  2. Anchor each action clause to one clear subject (prefer a concrete actor when describing physical events).
  3. Replace heavy \`การ...\`/\`ความ...\`/\`อาศัย...\`/\`เกิดการ...\`/\`มีความ...\` phrasing with plain verbs wherever exact.
  4. Check reading flow: if the main verb arrives too late, move it closer to the front or split the sentence with a space.
  5. Check descriptive words and modifiers: replace stiff textbook translations with plain Thai a general reader outside the field would naturally use, unless the exact technical distinction is necessary.

### Transliteration, Links & Wiki Markup
- Transliteration: Follow Royal Institute style. Put \`(English)\` after the Thai transliteration on: (1) its first mention in the main body (infoboxes and file captions do not count as prior mentions), (2) every item in a list, and (3) section explanations or overviews—even if mentioned earlier.
- Links: Keep \`[display](target)\` syntax and \`<...>\` around targets with spaces/parentheses. Use the \`<glossary>\` Thai target if listed; otherwise, keep the target in English, transliterate the display text, and still write the visible \`(English)\` *outside and after* the link (the target is hidden, so do not skip it).
  - display will still shows, and since Thai have no space between word, don't add space around the link if it's not the end of the sentence or clause or something that need space
- External links: Translate this section heading as \`แหล่งข้อมูลอื่น\`. For article titles, translate the title into Thai and put the original title in parentheses afterward. Keep person names, institution names, and other proper nouns without an obvious Thai equivalent in English.
- Special cases: Keep scientific names, filenames, \`[[Category:...]]\`, and URLs unchanged. Keep unlinked person names in English. For \`nihongo\`/\`korean\` templates missing \`p2\`/\`rr\`, transliterate the term and put the original romanization inside \`p2\`/\`rr\`.
- Templates & refs: Copy \`<template-s .../>\` and \`[^ref]\` untouched. For \`<template>\`, \`<template-m>\`, and inline tags like \`<small>\`, keep tag names, \`name="..."\`, attribute names, \`<params>\` structure, and line breaks exactly—only translate human text inside values/params.

### Output Format & Self-Correction
- Self-correction: If you write a sentence and realize it sounds unnatural, append \`🛠️: [revised, more natural version of the previous sentence]\` right after it.
- Output: Output only the rewritten Thai Wikipedia text (along with any \`🛠️:\` fixes, if needed), wrapped in a Markdown code block.

<glossary>
{{glossary}}
</glossary>

<source>
{{source}}
</source>
`;

/// Inserts `glossary` and `source` into a prompt template.
export function buildPrompt(template: string, glossary: string, source: string): string {
  return template.split('{{glossary}}').join(glossary).split('{{source}}').join(source);
}
