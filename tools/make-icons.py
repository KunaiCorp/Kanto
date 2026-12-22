# Génère toutes les icônes de Kanto depuis le dessin du logo (D28) : python tools/make-icons.py
# Sorties : app/assets/*.svg, app/src-tauri/icons/icon.ico + icon.png, tray.a8 (masque alpha 32 x 32 de la zone de notification)
# Prérequis : Pillow et Microsoft Edge (rendu SVG)
import os
import pathlib
import subprocess
import tempfile
from PIL import Image

Root = pathlib.Path(__file__).resolve().parent.parent
Assets = Root / 'app' / 'assets'
Icons = Root / 'app' / 'src-tauri' / 'icons'
Coral = '#d9480f'
Edge = r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'


def Glyph(Color, Wave, Id):
    """K massif traversé par une onde (découpe réelle, transparente), repère 64 x 64"""
    return (f'<mask id="{Id}" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64"><rect width="64" height="64" fill="#fff"/>'
            f'<path d="M2 32C9 20 15 20 22 32S35 44 42 32S55 20 62 32" fill="none" stroke="#000" stroke-width="{Wave}"/></mask>'
            f'<path mask="url(#{Id})" d="M10 7h14v18L41 7h17L36 31l22 26H41L24 38v19H10Z" fill="{Color}" stroke="{Color}" stroke-width="2" stroke-linejoin="round"/>')


def Svg(Body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">{Body}</svg>\n'


def Tile(Scale, Wave):
    # centre optique du K : x = 34, y = 32
    return Svg(f'<rect width="64" height="64" rx="14" fill="{Coral}"/>'
               f'<g transform="translate({32 - 34 * Scale:.2f} {32 - 32 * Scale:.2f}) scale({Scale})">{Glyph("#fff", Wave, "k")}</g>')


def Render(Source, Tmp):
    """SVG -> image RGBA 1024 x 1024 sur fond transparent"""
    Page, Out = Tmp / 'p.html', Tmp / 'p.png'
    Page.write_text('<style>*{margin:0}svg{display:block;width:1024px;height:1024px}</style>' + Source, encoding='utf-8')
    Out.unlink(missing_ok=True)
    subprocess.run([Edge, '--headless=new', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1', '--default-background-color=00000000',
                    f'--user-data-dir={Tmp / "edge"}', '--window-size=1024,1200', f'--screenshot={Out}', Page.as_uri()],
                   check=True, capture_output=True, timeout=60)
    with Image.open(Out) as Im:
        return Im.convert('RGBA').crop((0, 0, 1024, 1024))


def Main():
    Assets.mkdir(exist_ok=True)
    Large, Small = Tile(.72, 5), Tile(.86, 6.5)   # petites tailles : K plus grand, onde plus épaisse
    Mono = Svg(f'<g transform="translate(-2 0)">{Glyph("currentColor", 6.5, "k")}</g>')
    (Assets / 'kanto-logo.svg').write_text(Large, encoding='utf-8')
    (Assets / 'kanto-logo-small.svg').write_text(Small, encoding='utf-8')
    (Assets / 'kanto-mono.svg').write_text(Mono, encoding='utf-8')
    with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR'), ignore_cleanup_errors=True) as D:
        Tmp = pathlib.Path(D)
        L, S, M = Render(Large, Tmp), Render(Small, Tmp), Render(Mono, Tmp)
    Frames = [(S if N <= 32 else L).resize((N, N), Image.LANCZOS) for N in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
    Frames[-1].save(Icons / 'icon.ico', sizes=[F.size for F in Frames], append_images=Frames[:-1])
    L.resize((512, 512), Image.LANCZOS).save(Icons / 'icon.png')
    (Icons / 'tray.a8').write_bytes(M.resize((32, 32), Image.LANCZOS).getchannel('A').tobytes())
    with Image.open(Icons / 'icon.ico') as Ico:
        print('icon.ico :', sorted(Ico.info['sizes']))


Main()
