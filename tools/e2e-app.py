# Kanto app end-to-end test (Tauri executable):
#   test target window in the foreground → app launched with a WAV instead of the microphone, insertion limited
#   to the target's class → HUD screenshots during dictation → read back the received text
import ctypes, json, os, subprocess, sys, time
from ctypes import wintypes

Root = os.path.dirname(os.path.dirname(os.path.abspath(__file__))).replace('\\', '/')  # repo root, whatever the folder name
Exe = os.environ.get('WS_EXE', f'{Root}/target/release/kanto.exe')
Wav = sys.argv[1] if len(sys.argv) > 1 else f'{Root}/tools/audio/commandes.wav'
Shots = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.environ.get('TMPDIR', '.'), 'ws-e2e')
Expected = sys.argv[3] if len(sys.argv) > 3 else None
os.makedirs(Shots, exist_ok=True)

ctypes.windll.shcore.SetProcessDpiAwareness(2)
U = ctypes.windll.user32
U.FindWindowW.restype = wintypes.HWND
U.FindWindowExW.restype = wintypes.HWND
U.GetForegroundWindow.restype = wintypes.HWND
U.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
U.SendMessageW.restype = ctypes.c_ssize_t

def Shot(Name):
    # the whole desktop is captured: only on request (KANTO_SHOTS=1)
    if not os.environ.get('KANTO_SHOTS'): return
    # capture the whole primary screen (PowerShell, DPI aware)
    Ps = ("Add-Type -AssemblyName System.Windows.Forms,System.Drawing;"
          "Add-Type 'using System.Runtime.InteropServices;public class D{[DllImport(\"user32.dll\")]public static extern bool SetProcessDPIAware();}';[D]::SetProcessDPIAware()|Out-Null;"
          "$B=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds;$Bmp=New-Object System.Drawing.Bitmap $B.Width,$B.Height;"
          "$G=[System.Drawing.Graphics]::FromImage($Bmp);$G.CopyFromScreen($B.Location,[System.Drawing.Point]::Empty,$B.Size);"
          f"$Bmp.Save('{Shots}/{Name}.png');")
    subprocess.Popen(['powershell.exe', '-NoProfile', '-Command', Ps])

Target = subprocess.Popen([f'{Root}/tools/input-test/target/release/input-test.exe', 'target'])
Hwnd = None
for _ in range(100):
    Hwnd = U.FindWindowW('WsSpikeTarget', None)
    if Hwnd: break
    time.sleep(0.05)
Edit = U.FindWindowExW(Hwnd, None, os.environ.get('WS_TARGET_EDIT_CLASS', 'EDIT'), None)
U.keybd_event(0x12, 0, 0, 0); U.keybd_event(0x12, 0, 2, 0)
U.SetForegroundWindow(Hwnd)
time.sleep(0.3)
print('target in the foreground:', U.GetForegroundWindow() == Hwnd)

# isolated settings and models: touches neither the user's config nor models
Env = dict(os.environ, APPDATA=os.path.join(Shots, 'appdata'), KANTO_MODELS=os.environ.get('KANTO_MODELS', os.path.join(os.environ['LOCALAPPDATA'], 'Kanto', 'models')), KANTO_FILE=Wav, KANTO_INSERT_CLASS='WsSpikeTarget', KANTO_AUTOSTART='1', KANTO_EXIT_IDLE='1',
           KANTO_NO_BENCH='1', KANTO_MULTI_INSTANCE='1',
           KANTO_JOURNAL=os.path.join(Shots, 'journal.log'))
# sound off: while it plays, the start of listening is ignored (D31)
os.makedirs(os.path.join(Env['APPDATA'], 'Kanto'), exist_ok=True)
open(os.path.join(Env['APPDATA'], 'Kanto', 'config.json'), 'w', encoding='utf-8').write(os.environ.get('KANTO_TEST_CONFIG', '{"soundVolume": 0}'))
T0 = time.time()
App = subprocess.Popen([Exe], env=Env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding='utf-8', errors='replace')
Lost = 0
for T in [1.0, 3.0, 5.2, 7.2, 12.0, 16.9]:
    while time.time() - T0 < T: time.sleep(0.05)
    Shot(f'hud-{T:04.1f}s')
    if U.GetForegroundWindow() != Hwnd: Lost += 1
try:
    Out = App.communicate(timeout=90)[0]
except subprocess.TimeoutExpired:
    App.kill(); Out = App.communicate()[0]; print('!! app killed by the test (timeout)')
print('--- app output ---'); print(Out.strip()); print('-----------------------')
print('focus lost by the target during dictation:', Lost, 'times out of 6 checks')

N = U.SendMessageW(Edit, 0x000E, 0, 0)
Buf = ctypes.create_unicode_buffer(N + 1)
U.SendMessageW(Edit, 0x000D, N + 1, ctypes.cast(Buf, ctypes.c_void_p).value)
Got = Buf.value.replace('\r\n', '\n')
print('--- received by the window ---'); print(Got); print('---------------------------')
if Expected is not None:
    print('identical to expected:', Got == Expected.replace('\\n', '\n'))
U.PostMessageW(Hwnd, 0x0010, 0, 0)
time.sleep(0.3); Target.kill()
if os.environ.get('KANTO_SHOTS'): print('screenshots:', Shots)
