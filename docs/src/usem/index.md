# µSEM family

µSEM is a family of static embedding models for microcontrollers. A firmware
author should be able to reserve a known amount of flash for language support
and still match a paraphrased command or find the right passage in a manual.

The models target smart homes, industrial maintenance, robotics, edge
diagnostics, IoT, and other embedded devices. Research behind the models happens
in the [µSEM repository](https://github.com/veeso/usem). The
[available models](../models.md) page shows how to embed one.

## Released models

Each model links to its pinned revision, and each revision links to the ESP32-S3
measurements in its `board.json`.

| Model                                                                                                                         | Pinned revision                                                                                                                                            | Languages          | Parameters | Model data (bytes) | Firmware image (bytes) | Peak heap (bytes) | Warm search (µs) |     Manual Hit@3 |
| ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ | ---------: | -----------------: | ---------------------: | ----------------: | ---------------: | ---------------: |
| [`usem-500k-en`](https://huggingface.co/veeso/usem-500k-en/tree/5f7084f9c9dbd1a129d7f086108503982c73e395)                     | [`5f7084f9c9dbd1a129d7f086108503982c73e395`](https://huggingface.co/veeso/usem-500k-en/blob/5f7084f9c9dbd1a129d7f086108503982c73e395/board.json)           | English            |    512,000 |            666,252 |                890,272 |             4,000 |              513 |           63.35% |
| [`usem-1m-en`](https://huggingface.co/veeso/usem-1m-en/tree/ede5906bed07b15e93e86f1744109de7b9b4cb7c)                         | [`ede5906bed07b15e93e86f1744109de7b9b4cb7c`](https://huggingface.co/veeso/usem-1m-en/blob/ede5906bed07b15e93e86f1744109de7b9b4cb7c/board.json)             | English            |  1,024,000 |          1,336,624 |              1,610,800 |             4,000 |              522 |           65.84% |
| [`usem-500k-it`](https://huggingface.co/veeso/usem-500k-it/tree/4531df291d0086798bb67e57a77db23eaefa7a76)                     | [`4531df291d0086798bb67e57a77db23eaefa7a76`](https://huggingface.co/veeso/usem-500k-it/blob/4531df291d0086798bb67e57a77db23eaefa7a76/board.json)           | Italian            |    512,000 |            662,340 |                889,888 |             4,088 |              629 |           61.54% |
| [`usem-1m-it`](https://huggingface.co/veeso/usem-1m-it/tree/03c0b949b27e065cb1da2ea64ddaa22d420ded0d)                         | [`03c0b949b27e065cb1da2ea64ddaa22d420ded0d`](https://huggingface.co/veeso/usem-1m-it/blob/03c0b949b27e065cb1da2ea64ddaa22d420ded0d/board.json)             | Italian            |  1,024,000 |          1,327,148 |              1,551,312 |             4,088 |              697 |           59.73% |
| [`usem-500k-fr`](https://huggingface.co/veeso/usem-500k-fr/tree/fc8c9be18230ccdaf944838768f6c4fedd87f822)                     | [`fc8c9be18230ccdaf944838768f6c4fedd87f822`](https://huggingface.co/veeso/usem-500k-fr/blob/fc8c9be18230ccdaf944838768f6c4fedd87f822/board.json)           | French             |    512,000 |            663,084 |                889,888 |             4,120 |              603 |           61.31% |
| [`usem-1m-fr`](https://huggingface.co/veeso/usem-1m-fr/tree/15c1dde63a3dcd68dc4d724d2203d5bd20b50066)                         | [`15c1dde63a3dcd68dc4d724d2203d5bd20b50066`](https://huggingface.co/veeso/usem-1m-fr/blob/15c1dde63a3dcd68dc4d724d2203d5bd20b50066/board.json)             | French             |  1,024,000 |          1,327,828 |              1,552,032 |             4,120 |              620 |           58.14% |
| [`usem-500k-de`](https://huggingface.co/veeso/usem-500k-de/tree/13a0b2c47dd9840a7c31fe009dbc55d0e7593f57)                     | [`13a0b2c47dd9840a7c31fe009dbc55d0e7593f57`](https://huggingface.co/veeso/usem-500k-de/blob/13a0b2c47dd9840a7c31fe009dbc55d0e7593f57/board.json)           | German             |    512,000 |            663,888 |                889,888 |             4,056 |              636 |           54.75% |
| [`usem-1m-de`](https://huggingface.co/veeso/usem-1m-de/tree/9f65fea82b2f28d0bc937fd6b8071d752a007695)                         | [`9f65fea82b2f28d0bc937fd6b8071d752a007695`](https://huggingface.co/veeso/usem-1m-de/blob/9f65fea82b2f28d0bc937fd6b8071d752a007695/board.json)             | German             |  1,024,000 |          1,327,656 |              1,551,760 |             4,056 |              659 |           57.69% |
| [`usem-500k-zh`](https://huggingface.co/veeso/usem-500k-zh/tree/60834acb0996d7ea76da9593a7c9941871b9cd80)                     | [`60834acb0996d7ea76da9593a7c9941871b9cd80`](https://huggingface.co/veeso/usem-500k-zh/blob/60834acb0996d7ea76da9593a7c9941871b9cd80/board.json)           | Simplified Chinese |    512,000 |            651,448 |                889,888 |             3,932 |              501 |           61.76% |
| [`usem-1m-zh`](https://huggingface.co/veeso/usem-1m-zh/tree/70d8ec805814f0a79316fde08193d93baff03fbb)                         | [`70d8ec805814f0a79316fde08193d93baff03fbb`](https://huggingface.co/veeso/usem-1m-zh/blob/70d8ec805814f0a79316fde08193d93baff03fbb/board.json)             | Simplified Chinese |  1,024,000 |          1,320,392 |              1,545,248 |             3,932 |              498 |           62.67% |
| [`usem-500k-es`](https://huggingface.co/veeso/usem-500k-es/tree/af6a9a7b281cf22932f74c2cfae96c9937f0b7cf)                     | [`af6a9a7b281cf22932f74c2cfae96c9937f0b7cf`](https://huggingface.co/veeso/usem-500k-es/blob/af6a9a7b281cf22932f74c2cfae96c9937f0b7cf/board.json)           | Spanish            |    512,000 |            663,340 |                889,888 |             4,108 |              602 |           60.86% |
| [`usem-1m-es`](https://huggingface.co/veeso/usem-1m-es/tree/1b42605855d74c4a40c1b000a6c2e4ab16d1fe97)                         | [`1b42605855d74c4a40c1b000a6c2e4ab16d1fe97`](https://huggingface.co/veeso/usem-1m-es/blob/1b42605855d74c4a40c1b000a6c2e4ab16d1fe97/board.json)             | Spanish            |  1,024,000 |          1,328,512 |              1,552,720 |             4,108 |              634 |           61.09% |
| [`usem-500k-multilingual`](https://huggingface.co/veeso/usem-500k-multilingual/tree/c1398d9656747249856ba2fbd6d32a58770d3d14) | [`c1398d9656747249856ba2fbd6d32a58770d3d14`](https://huggingface.co/veeso/usem-500k-multilingual/blob/c1398d9656747249856ba2fbd6d32a58770d3d14/board.json) | all six            |  1,709,696 |          2,225,776 |              2,462,752 |    3,932 to 4,120 |       498 to 720 | 57.92% to 61.09% |
| [`usem-1m-multilingual`](https://huggingface.co/veeso/usem-1m-multilingual/tree/5457ac96982a92460a3e425b4f89162059a7c454)     | [`5457ac96982a92460a3e425b4f89162059a7c454`](https://huggingface.co/veeso/usem-1m-multilingual/blob/5457ac96982a92460a3e425b4f89162059a7c454/board.json)   | all six            |  2,781,184 |          3,627,004 |              3,904,544 |    3,932 to 4,120 |       510 to 773 | 57.47% to 62.44% |

To run the translated search cases on the host or ESP32-S3, select a dedicated
edition in the [baseline recipes](../baseline.md#dedicated-µsem-language-editions).

## Limits

- Scores are Hit@3 on held-out manual questions, from each model card.
  Multilingual models show the range over their six languages.
- Give every command intent your own example phrases and test them. With
  esp-agent's default policy, between 15.60% and 21.00% of the held-out commands
  reach the right intent.
- Never let a match run an unsafe action without confirmation.
- The manuals and test questions outside English are machine translated.
- The numbers come from one ESP32-S3. The firmware image is the `baseline`
  example.
- `usem-1m-multilingual` needs almost all of a 4 MB flash, so use it on larger
  boards.
