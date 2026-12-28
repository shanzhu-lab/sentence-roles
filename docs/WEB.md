# The WebAssembly module

`nix build .#web` writes `result/`:

| File                  | Holds                                                                |
| --------------------- | -------------------------------------------------------------------- |
| `sentence-roles.wasm` | the rules, with the dictionary of jieba                              |
| `NOTICE.md`           | the authors and licenses of everything in the module, with the texts |
| `LICENSES/`           | the text of each license of `sentence-roles`                         |

The module imports nothing, so a page starts it without generated code.
Its interface is one buffer and two functions:

| Function         | Does                                                                                |
| ---------------- | ----------------------------------------------------------------------------------- |
| `reserve(bytes)` | makes room for a sentence and returns its address                                   |
| `analyze()`      | replaces the sentence in the buffer by its analysis and returns the address of that |

The sentence is UTF-8, with a NUL between two tokens.
The analysis is JSON in UTF-8, with a NUL at its end.

```js
const { instance } = await WebAssembly.instantiateStreaming(fetch('sentence-roles.wasm'));
const { memory, reserve, analyze } = instance.exports;

function rolesOf(tokens) {
	const sentence = new TextEncoder().encode(tokens.join('\0'));
	const room = reserve(sentence.length);
	new Uint8Array(memory.buffer).set(sentence, room);
	const start = analyze();
	const bytes = new Uint8Array(memory.buffer);
	return JSON.parse(new TextDecoder().decode(bytes.subarray(start, bytes.indexOf(0, start))));
}
```

Either function may grow the memory, which detaches `memory.buffer`, so the view of it is made after each call.
The first analysis reads the dictionary and takes about 0.1 s, a later one far less than a millisecond.
The module then holds about 42 MB.

`rolesOf(['我', '喜欢', '看', '书'])` is:

```json
{
  "roles": [
    { "role": "subject", "start": 0, "end": 1 },
    { "role": "predicate", "start": 1, "end": 2 },
    { "role": "predicate", "start": 2, "end": 3 },
    { "role": "object", "start": 3, "end": 4 }
  ],
  "phrases": [{ "role": "object", "start": 2, "end": 4 }]
}
```

`roles` and `phrases` are those of `Analysis`, each group from the token at `start` up to the one before `end`.
A role is `subject`, `predicate`, `object`, `attributive`, `adverbial`, `complement` or `pivot`.
A sentence the rules do not settle has empty lists.
