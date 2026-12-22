# Composants tiers

Ces composants restent soumis à leur propre licence, et non à la licence de Kanto.

| Composant | Licence | Présence |
|---|---|---|
| [whisper.cpp et ggml](https://github.com/ggml-org/whisper.cpp) | MIT | DLL de la version portable |
| [Silero VAD](https://github.com/snakers4/silero-vad) | MIT | Modèle téléchargé par l'application |
| [Modèles Whisper (OpenAI)](https://github.com/openai/whisper) | MIT | Téléchargés par l'application |
| [Parakeet TDT 0.6B v3 (NVIDIA)](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), converti au format [ggml](https://huggingface.co/ggml-org/parakeet-GGUF) | CC-BY-4.0 | Modèle téléchargé par l'application |
| Runtimes Microsoft Visual C++ et OpenMP | Redistribuables Microsoft | DLL de la version portable |
| Crates Rust et paquets npm (Tauri, Vue, Symphonia…) | Principalement MIT ou Apache-2.0, quelques crates MPL-2.0 | Textes dans `THIRD-PARTY-LICENSES.txt`, généré et livré avec les binaires |

## whisper.cpp et ggml

```
MIT License

Copyright (c) 2023-2026 The ggml authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Silero VAD

```
MIT License

Copyright (c) 2020-present Silero Team

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
