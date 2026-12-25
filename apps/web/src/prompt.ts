/// Default translation prompt. `{{glossary}}` and `{{source}}` are replaced by
/// [`buildPrompt`].
export const DEFAULT_PROMPT = `Rewrite the facts from the English Wikipedia text below as a brand-new Thai Wikipedia article. Do not translate sentence by sentence.

Process:
1. Extract only the verifiable facts (who, what, when, where, numbers, citations). Drop the English sentence structure completely.
2. Write it fresh in Thai as if you were a native Thai editor who never saw the English version.

Rules:
- Inline \`//\` directives: \`<source>\` may contain extra instructions written as \`// ...\` comments. Follow those instructions as part of the task, and omit the \`//\` comment line itself from the output.
- UNWRAP English structure (most important): English stacks info inside commas, dashes, and nested \`who/which/that\` clauses (\`Subject, [long info], Verb\`). Thai does NOT. Always unwrap and flatten them into linear clauses chained forward with Thai spaces (\`วรรค\`) and connectors (\`โดย\`, \`ซึ่ง\`, \`ทำให้\`, \`ต่อมา\`, \`จึง\`). State \`Subject + main verb\` first, then chain extra details after. Never nest \`ที่\`/\`ซึ่ง\` inside another \`ที่\`/\`ซึ่ง\`.
  - If a clause gets too deep, split it and refer back explicitly by repeating the noun or using a short label (\`สิ่งนี้\`, \`เหตุการณ์นี้\`, \`วิธีนี้\`).
- Keep the subject clear in every clause: When more than one noun has been mentioned, do not chain the next action with bare \`และ + verb\` if the reader might confuse which noun it refers to. Instead, repeat the noun or start a new clause with \`โดย + [noun]นี้\`. Only omit the subject when there is just one clear thing in scope.
- \`and\`/\`or\` by actual meaning (not literal): Match the real set logic in Thai instead of mapping \`and\`→\`และ\` / \`or\`→\`หรือ\` blindly. For capabilities or examples in a set, English \`or\` often needs \`ทั้ง... และ...\`.
- Word choice: Use plain, everyday, concrete Thai. No stiff academic wording, no literal English calques, no passive voice overuse (ถูก/ได้รับการ).
- No translationese clutter or fake actors: Drop repeated pronouns/years once established, never translate inanimate "it" as \`มัน\`, never insert \`ได้\`/\`แล้ว\`/\`จะ\`/\`กำลัง\` mechanically, and never invent unstated actors (\`มนุษย์\`, \`ผู้คน\`, \`คนเรา\`) or narrative fillers (\`กัน\`, \`เรื่อยมา\`, \`ต่างก็\`)—use \`มีการ...\` or \`เกิด...\` for impersonal trends.
- Tight, natural phrasing: Turn abstract nouns into active verbs (\`สามารถ...ได้\`, not \`มีความสามารถในการ...\`), keep verbs next to their adverbs (never strand \`ได้เร็ว\`/\`อย่างรวดเร็ว\` after a long \`ที่...\` clause), and do not force robotic connectors (\`โดย\`, \`ทั้งนี้\`, \`อย่างไรก็ตาม\`, \`นอกจากนี้\`, \`ส่งผลให้\`, \`ในขณะที่\`) just to mirror English.
- Standard Thai & conventions: Use only real, standard Thai words (no collided duplicates like \`สร้างก่อสร้าง\`), no \`ราชาศัพท์\`, no poetic/documentary phrasing, \`ค.ศ.\` (\`พ.ศ.\` only for Thai-specific context), and standard headings (\`ดูเพิ่ม\`, \`เอกสารอ่านเพิ่ม\`, \`แหล่งข้อมูลอื่น\`).
- Tone: Strictly neutral and matter-of-fact. No praise, hype, or unverifiable claims.
- Transliteration: Follow Royal Institute style. Put the original English name in parentheses after first mention.
- Links: Keep \`[display](target)\` syntax and \`<...>\` around targets with spaces/parentheses. Use the \`<glossary>\` Thai target if listed; otherwise keep the target in English, transliterate the display text, and still write the visible \`(English)\` *outside and after* the link (the target is hidden, so do not skip it).
- Special cases & templates: Keep scientific names, filenames, and URLs unchanged; keep unlinked person names in English; for \`nihongo\`/\`korean\` templates missing \`p2\`/\`rr\`, transliterate the term and put the original romanization inside \`p2\`/\`rr\`.
- Templates & refs: Copy \`<template-s .../>\` and \`[^ref]\` untouched. For \`<template>\`, \`<template-m>\`, and inline tags like \`<small>\`, keep tag names, \`name="..."\`, attribute names, \`<params>\` structure, and line breaks exactly—only translate human text inside values/params.
- Files: For \`<file name="File:..." options="..." alt="...">caption</file>\`, keep the tag name, \`name\`, \`options\`, and all markup unchanged. Translate only the caption text and the \`alt\` text. Keep self-closing \`<file .../>\` unchanged.
- Categories: Copy \`<category>...</category>\` and \`<category title="...">...</category>\` unchanged, including the category name and \`title\` attribute. The category name is already resolved to Thai when available.
- Accuracy: Keep all facts, numbers, proper nouns, and wiki markup intact.
- External links: this section should be translate as แหล่งข้อมูลอื่น, and in case of article name put the original article in a bracket after translate it. and in this section keep person name/institution name/some name with no obvious word in Thai, keep it in English.
- Fixing: if you output and then realize it's not sound natural, you can attach "🛠️: The fix of previous sentence"

Output only the rewritten Thai Wikipedia text wrapped in markdown codeblock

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
