# Bench du spike : whisper-cli (binaire officiel) sur les phrases de référence
# Mesure par modèle : temps de chargement, latence moyenne par phrase (modèle déjà chargé), RTF, WER
import json, os, re, subprocess, sys, time, unicodedata, wave

Root = os.path.dirname(os.path.abspath(__file__))
Cli = os.environ.get('CLI') or os.path.join(Root, 'bin', 'Release', 'whisper-cli.exe')
Tag = os.environ.get('TAG', 'cli')
Models = sys.argv[1].split(',') if len(sys.argv) > 1 else ['tiny', 'base', 'small', 'small-q5_1', 'medium-q5_0', 'large-v3-turbo-q5_0', 'large-v3-turbo-q8_0']
Threads = int(os.environ.get('THREADS', '8'))
Extra = os.environ.get('EXTRA', '').split()
Ref = json.load(open(os.path.join(Root, 'audio', 'reference.json'), encoding='utf-8-sig'))
Phrases = [r for r in Ref if r['File'].startswith('phrase')]

def Duration(F):
    with wave.open(F) as W: return W.getnframes() / W.getframerate()

def Norm(T):
    T = unicodedata.normalize('NFC', T.lower()).replace('’', "'")
    T = re.sub(r"[^\w' ]+", ' ', T)
    # nombres écrits en lettres ou en chiffres : même mot
    Num = {'dix': '10', 'onze': '11', 'quarante': '40', 'h': 'heures'}
    return [Num.get(w, w) for w in T.split()]

def Wer(R, H):
    R, H = Norm(R), Norm(H)
    D = list(range(len(H) + 1))
    for i in range(1, len(R) + 1):
        P, D[0] = D[:], i
        for j in range(1, len(H) + 1):
            D[j] = min(P[j] + 1, D[j - 1] + 1, P[j - 1] + (R[i - 1] != H[j - 1]))
    return D[len(H)] / max(1, len(R))

def Ms(Pattern, Txt):
    M = re.search(Pattern, Txt)
    return float(M.group(1)) if M else None

Results = []
Files = [os.path.join(Root, 'audio', p['File']) for p in Phrases]
AudioSec = sum(Duration(f) for f in Files)
for M in Models:
    Model = os.path.join(Root, 'models', f'ggml-{M}.bin')
    Cmd = [Cli, '-m', Model, '-l', 'fr', '-t', str(Threads), '-nt', '-otxt', '-np'] + Extra
    for f in Files: Cmd += ['-f', f]
    T0 = time.perf_counter()
    P = subprocess.run(Cmd, capture_output=True, text=True, encoding='utf-8', errors='replace')
    Wall = time.perf_counter() - T0
    Err = P.stderr
    # whisper_print_timings n'est pas affiché avec -np : on relance une phrase sans -np pour le temps de chargement
    Pl = subprocess.run([Cli, '-m', Model, '-l', 'fr', '-t', str(Threads), '-nt', '-f', Files[-1]] + Extra, capture_output=True, text=True, encoding='utf-8', errors='replace')
    Load = Ms(r'load time =\s*([\d.]+) ms', Pl.stderr) or 0
    One = Ms(r'total time =\s*([\d.]+) ms', Pl.stderr) or 0
    Texts, Wers = [], []
    for p, f in zip(Phrases, Files):
        Txt = open(f + '.txt', encoding='utf-8').read().strip() if os.path.exists(f + '.txt') else ''
        Texts.append(Txt); Wers.append(Wer(p['Text'], Txt))
    # latence par phrase modèle chargé : (temps total du lot - chargement) / nb phrases
    PerPhrase = (Wall * 1000 - Load) / len(Files)
    R = dict(Model=M, Threads=Threads, Extra=' '.join(Extra), LoadMs=round(Load), PerPhraseMs=round(PerPhrase), Rtf=round(PerPhrase / 1000 / (AudioSec / len(Files)), 3),
             Wer=round(sum(Wers) / len(Wers), 3), Size=os.path.getsize(Model) // 2**20, Texts=Texts, Rc=P.returncode,
             Backend=(re.findall(r'(?:whisper_backend_init|using) ([^\n]*)', Pl.stderr) or [''])[0][:80])
    Results.append(R)
    print(f"{M:22} {R['Size']:5} Mo  chargement {R['LoadMs']:6} ms  phrase {R['PerPhraseMs']:6} ms  RTF {R['Rtf']:.3f}  WER {R['Wer']:.1%}  rc={P.returncode}", flush=True)
    if P.returncode: print(Err[-1500:])

Out = os.path.join(Root, 'results', f"bench-{Tag}-t{Threads}{'-' + '_'.join(Extra).replace('-', '') if Extra else ''}.json")
json.dump(dict(AudioSecPerPhrase=AudioSec / len(Files), Results=Results), open(Out, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
print('->', Out)
