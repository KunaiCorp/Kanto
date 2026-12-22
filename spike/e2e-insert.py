# Test de bout en bout : pipeline --insert-class vers la fenêtre de test d'input-test, puis relecture du texte reçu
import ctypes, json, os, subprocess, sys, time
from ctypes import wintypes

Root = os.path.dirname(os.path.abspath(__file__)).replace('\\', '/')
U = ctypes.windll.user32
U.FindWindowW.restype = wintypes.HWND
U.FindWindowExW.restype = wintypes.HWND
U.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
U.SendMessageW.restype = ctypes.c_ssize_t

Target = subprocess.Popen([f'{Root}/input-test/target/release/input-test.exe', 'target'])
Hwnd = None
for _ in range(100):
    Hwnd = U.FindWindowW('WsSpikeTarget', None)
    if Hwnd: break
    time.sleep(0.05)
Edit = U.FindWindowExW(Hwnd, None, 'EDIT', None)
U.keybd_event(0x12, 0, 0, 0); U.keybd_event(0x12, 0, 2, 0)  # Alt : lève le verrou de premier plan
U.SetForegroundWindow(Hwnd)
time.sleep(0.3)
print('cible au premier plan :', U.GetForegroundWindow() == Hwnd)

P = subprocess.run([f'{Root}/pipeline/target/release/pipeline.exe', '--file', sys.argv[1], '--insert-class', 'WsSpikeTarget',
                    '--out', f'{Root}/results/pipe-insert.json'], capture_output=True, text=True, encoding='utf-8')
Lines = [l for l in P.stdout.splitlines() if 'FINAL' in l or 'COMMANDE' in l or 'ignorée' in l]
print('\n'.join(Lines))

N = U.SendMessageW(Edit, 0x000E, 0, 0)  # WM_GETTEXTLENGTH
Buf = ctypes.create_unicode_buffer(N + 1)
U.SendMessageW(Edit, 0x000D, N + 1, ctypes.cast(Buf, ctypes.c_void_p).value)  # WM_GETTEXT
Got = Buf.value.replace('\r\n', '\n')
Doc = json.load(open(f'{Root}/results/pipe-insert.json', encoding='utf-8'))['document']
print('--- reçu par la fenêtre ---'); print(Got); print('---------------------------')
print('identique au document produit :', Got == Doc)
U.PostMessageW(Hwnd, 0x0010, 0, 0)  # WM_CLOSE
time.sleep(0.3); Target.kill()
