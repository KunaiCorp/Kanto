# Reproduit l'insertion dans le contrôle du Bloc-notes (RichEditD2DPT) hébergé par NOTRE fenêtre de test :
# même rafale SendInput KEYEVENTF_UNICODE que core/src/insert.rs, puis variantes cadencées
import ctypes, os, subprocess, sys, time
from ctypes import wintypes
U = ctypes.windll.user32
U.FindWindowW.restype = wintypes.HWND; U.FindWindowExW.restype = wintypes.HWND; U.GetForegroundWindow.restype = wintypes.HWND
U.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]; U.SendMessageW.restype = ctypes.c_ssize_t

class KI(ctypes.Structure): _fields_ = [('wVk', wintypes.WORD), ('wScan', wintypes.WORD), ('dwFlags', wintypes.DWORD), ('time', wintypes.DWORD), ('dwExtraInfo', ctypes.c_size_t)]
class MI(ctypes.Structure): _fields_ = [('dx', wintypes.LONG), ('dy', wintypes.LONG), ('mouseData', wintypes.DWORD), ('dwFlags', wintypes.DWORD), ('time', wintypes.DWORD), ('dwExtraInfo', ctypes.c_size_t)]
class UN(ctypes.Union): _fields_ = [('ki', KI), ('mi', MI)]
class INPUT(ctypes.Structure): _fields_ = [('type', wintypes.DWORD), ('u', UN)]

def Events(Text):
    V = []
    for C in Text:
        for F in (4, 4 | 2):  # KEYEVENTF_UNICODE, | KEYUP
            I = INPUT(); I.type = 1; I.u.ki = KI(0, ord(C), F, 0, 0); V.append(I)
    return V

def Send(V):
    A = (INPUT * len(V))(*V); return U.SendInput(len(V), A, ctypes.sizeof(INPUT))

Cls, Dll = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ''
P = subprocess.Popen([os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'spike/input-test/target/release/input-test.exe'), 'target'], env=dict(os.environ, WS_TARGET_EDIT_CLASS=Cls, WS_TARGET_EDIT_DLL=Dll))
for _ in range(100):
    H = U.FindWindowW('WsSpikeTarget', None)
    if H: break
    time.sleep(0.05)
E = U.FindWindowExW(H, None, Cls, None)
U.keybd_event(0x12, 0, 0, 0); U.keybd_event(0x12, 0, 2, 0); U.SetForegroundWindow(H); time.sleep(0.5)

def Text():
    N = U.SendMessageW(E, 0x0E, 0, 0); B = ctypes.create_unicode_buffer(N + 1); U.SendMessageW(E, 0x0D, N + 1, ctypes.cast(B, ctypes.c_void_p).value); return B.value

Phrase = 'On peut faire un nouvel essai. '
for Mode in ['rafale', 'par caractère 2 ms', 'paquets de 8', 'rafale']:
    if U.GetForegroundWindow() != H: print('cible sans focus : arrêt'); break
    U.SendMessageW(E, 0x000C, 0, ctypes.cast(ctypes.c_wchar_p(''), ctypes.c_void_p).value)  # WM_SETTEXT vide
    time.sleep(0.2)
    T0 = time.perf_counter()
    if Mode == 'rafale': Send(Events(Phrase))
    elif Mode.startswith('par'):
        for C in Phrase: Send(Events(C)); time.sleep(0.002)
    else:
        for I in range(0, len(Phrase), 8): Send(Events(Phrase[I:I+8])); time.sleep(0.01)
    Dt = (time.perf_counter() - T0) * 1000
    time.sleep(1.0)
    R = Text()
    print(f'{Mode:20s} {Dt:5.0f} ms  OK={R == Phrase}  reçu={R!r}')
U.PostMessageW(H, 0x0010, 0, 0); time.sleep(0.3); P.kill()
