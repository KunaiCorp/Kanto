# Test du déplacement du HUD (D16) : glisser la capsule à la souris (vraie souris, ~2 s), vérifier que
# la fenêtre cible garde le focus et ne reçoit pas le clic, que la position est mémorisée et reprise au relancement
import ctypes, json, os, subprocess, sys, time
from ctypes import wintypes

Root = 'C:/dev/Whisper_soft'
Exe = os.environ.get('WS_EXE', f'{Root}/target/release/whisper-soft.exe')
Scratch = sys.argv[1]
AppData = os.path.join(Scratch, 'appdata-drag')
ctypes.windll.shcore.SetProcessDpiAwareness(2)
U = ctypes.windll.user32
for F in ['FindWindowW', 'FindWindowExW', 'GetForegroundWindow']: getattr(U, F).restype = wintypes.HWND
U.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
U.SendMessageW.restype = ctypes.c_ssize_t

def Rect(H):
    R = wintypes.RECT(); U.GetWindowRect(H, ctypes.byref(R)); return (R.left, R.top, R.right, R.bottom)

def FindHud(Pid):
    Found = []
    Proto = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def Cb(H, _):
        P = wintypes.DWORD(); U.GetWindowThreadProcessId(H, ctypes.byref(P))
        T = ctypes.create_unicode_buffer(64); U.GetWindowTextW(H, T, 64)
        R = Rect(H)
        # HUD = fenêtre visible du processus, titre « Whisper_soft », WS_EX_NOACTIVATE, au moins 300 px de large
        if P.value == Pid and U.IsWindowVisible(H) and T.value == 'Whisper_soft' and U.GetWindowLongW(H, -20) & 0x08000000 and R[2] - R[0] >= 300:
            Found.append(H)
        return True
    U.EnumWindows(Proto(Cb), 0)
    return Found[0] if Found else None

def Launch():
    Env = dict(os.environ, APPDATA=AppData, WHISPER_SOFT_MODELS=f'{Root}/spike/models', WHISPER_SOFT_FILE=f'{Root}/spike/audio/enchaine.wav',
               WHISPER_SOFT_INSERT_CLASS='WsSpikeTarget', WHISPER_SOFT_AUTOSTART='1', WHISPER_SOFT_NO_BENCH='1', WHISPER_SOFT_MULTI_INSTANCE='1')
    P = subprocess.Popen([Exe], env=Env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        time.sleep(0.1)
        H = FindHud(P.pid)
        if H: return P, H
    P.kill(); raise SystemExit('HUD introuvable')

def EditText(Edit):
    N = U.SendMessageW(Edit, 0x000E, 0, 0); B = ctypes.create_unicode_buffer(N + 1)
    U.SendMessageW(Edit, 0x000D, N + 1, ctypes.cast(B, ctypes.c_void_p).value); return B.value

import shutil; shutil.rmtree(AppData, ignore_errors=True)
Target = subprocess.Popen([f'{Root}/spike/input-test/target/release/input-test.exe', 'target'])
for _ in range(100):
    Hwnd = U.FindWindowW('WsSpikeTarget', None)
    if Hwnd: break
    time.sleep(0.05)
Edit = U.FindWindowExW(Hwnd, None, 'EDIT', None)
U.keybd_event(0x12, 0, 0, 0); U.keybd_event(0x12, 0, 2, 0); U.SetForegroundWindow(Hwnd); time.sleep(0.3)

App, Hud = Launch()
time.sleep(2.5)  # modèles chargés, HUD visible (« À l'écoute »)
R0 = Rect(Hud)
print('HUD avant :', R0)
Saved = wintypes.POINT(); U.GetCursorPos(ctypes.byref(Saved))
Cx, Cy = (R0[0] + R0[2]) // 2, R0[1] + 30  # centre de la capsule (44 px de haut, 8 px de marge basse)
# garde-fou : ne jamais cliquer ailleurs que sur le HUD (un clic raté atterrirait dans la fenêtre de l'utilisateur)
if not (R0[2] - R0[0] >= 300 and R0[0] <= Cx < R0[2] and R0[1] <= Cy < R0[3] and U.GetForegroundWindow() == Hwnd):
    App.kill(); Target.kill(); raise SystemExit(f'abandon : HUD mal localisé {R0} ou cible sans focus, aucun clic envoyé')
Dx, Dy = -500, -300
U.SetCursorPos(Cx, Cy); time.sleep(0.1)
U.mouse_event(0x0002, 0, 0, 0, 0); time.sleep(0.1)               # bouton gauche enfoncé
Sw, Sh = U.GetSystemMetrics(0), U.GetSystemMetrics(1)
for I in range(1, 21):
    X, Y = Cx + Dx * I // 20, Cy + Dy * I // 20
    # déplacement absolu (MOUSEEVENTF_MOVE | ABSOLUTE) : un vrai événement souris, vu par le hook bas niveau
    U.mouse_event(0x8001, X * 65535 // (Sw - 1), Y * 65535 // (Sh - 1), 0, 0)
    time.sleep(0.02)
U.mouse_event(0x0004, 0, 0, 0, 0); time.sleep(0.4)                # bouton relâché
U.SetCursorPos(Saved.x, Saved.y)
R1 = Rect(Hud)
print('HUD après :', R1, '→ déplacement', (R1[0] - R0[0], R1[1] - R0[1]), 'attendu', (Dx, Dy))
print('cible toujours au premier plan :', U.GetForegroundWindow() == Hwnd)
print('texte reçu pendant le glisser (doit rester vide ou ne contenir que la dictée) :', repr(EditText(Edit)[:60]))
time.sleep(0.5)
Pos = os.path.join(AppData, 'Whisper_soft', 'hud.json')
print('hud.json :', open(Pos, encoding='utf-8').read().replace('\n', ' ') if os.path.exists(Pos) else 'ABSENT')
App.kill(); time.sleep(0.8)

App, Hud = Launch(); time.sleep(2.5)
R2 = Rect(Hud)
print('après relancement :', R2, 'identique :', R2 == R1)
App.kill()
U.PostMessageW(Hwnd, 0x0010, 0, 0); time.sleep(0.3); Target.kill()
