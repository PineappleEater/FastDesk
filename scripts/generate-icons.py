"""Derive desktop, web and native mobile assets from the same SVG paths."""
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
LOGO = ROOT / 'assets/logo'
WEB = ROOT / 'web/site/public'
IOS = ROOT / 'apps/mobile/ios/FastDeskMobile/Assets.xcassets'
DRAWABLE = ROOT / 'apps/mobile/android/app/src/main/res/drawable'
mark = (LOGO / 'fastdesk-mark.svg').read_text()
svg = ET.fromstring(mark)
gradients = svg.find('{*}defs')
paths = svg.findall('{*}path')
# Serialize only the children of the source SVG for the framed variants.
ET.register_namespace('', 'http://www.w3.org/2000/svg')


def fragments(nodes, indent):
    chunks = []
    for node in nodes:
        ET.indent(node, space='  ', level=indent)
        xml = ET.tostring(node, encoding='unicode').strip()
        chunks.append('  ' * indent + xml.replace(' xmlns="http://www.w3.org/2000/svg"', '', 1))
    return '\n'.join(chunks) + '\n'


planes = fragments(paths, 2)
defs = fragments(gradients, 2)


def icon(full_bleed):
    # iOS and touch bookmarks use the platform mask and require opaque corners.
    tile = ('<rect width="512" height="512" fill="url(#porcelain)"/>' if full_bleed else
            '<rect x="28" y="28" width="456" height="456" rx="102" fill="url(#porcelain)" '
            'stroke="#DDE2EC" stroke-width="2"/>')
    scale = .84 if full_bleed else .75
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" fill="none">
  <defs>
    <linearGradient id="porcelain" x1="256" y1="28" x2="256" y2="484" gradientUnits="userSpaceOnUse">
      <stop stop-color="#FFFFFF"/>
      <stop offset="1" stop-color="#EEF2F7"/>
    </linearGradient>
{defs}  </defs>
  {tile}
  <g transform="translate(256 256) scale({scale}) translate(-256 -258)">
{planes}  </g>
</svg>
'''


def render(art, size, dest, height=None):
    subprocess.run(['rsvg-convert', '-w', str(size), '-h', str(height or size), '-o', dest],
                   input=art.encode(), check=True)


def android(name, scale):
    lines = [
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
        '    xmlns:aapt="http://schemas.android.com/aapt" android:width="108dp" android:height="108dp"',
        '    android:viewportWidth="512" android:viewportHeight="512">',
        f'    <group android:pivotX="256" android:pivotY="256" android:scaleX="{scale}" android:scaleY="{scale}">',
    ]
    for path in paths:
        fill = path.get('fill').removeprefix('url(#').removesuffix(')')
        gradient = gradients.find(f"{{*}}linearGradient[@id='{fill}']")
        coords = ' '.join(f'android:{key}="{gradient.get(attr)}"' for key, attr in
                          [('startX', 'x1'), ('startY', 'y1'), ('endX', 'x2'), ('endY', 'y2')])
        lines.extend([f'        <path android:pathData="{path.get("d")}">',
                      '            <aapt:attr name="android:fillColor">',
                      f'                <gradient android:type="linear" {coords}>'])
        for stop in gradient:
            lines.append('                    <item android:offset="{}" android:color="{}"/>'.format(
                stop.get('offset', '0'), stop.get('stop-color')))
        lines.extend(['                </gradient>', '            </aapt:attr>', '        </path>'])
    lines.extend(['    </group>', '</vector>'])
    (DRAWABLE / (name + '.xml')).write_text('\n'.join(lines) + '\n')


(LOGO / 'fastdesk-app-icon.svg').write_text(icon(False))
(WEB / 'logo-mark.svg').write_text(mark)
(WEB / 'favicon.svg').write_text(mark)
render(icon(True), 180, WEB / 'apple-touch-icon.png')
render(icon(True), 1024, IOS / 'AppIcon.appiconset/AppIcon-1024.png')
render(icon(True), 256, IOS / 'FastDeskMark.imageset/FastDeskMark.png')
android('fd_brand', 1)
android('fd_mark', .72)

for theme, ink in [('light', '#1d1d1f'), ('dark', '#f0f6fc')]:
    lockup = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 230 56" width="230" height="56" fill="none">
  <defs>
{defs}  </defs>
  <g transform="translate(14 5) scale(0.0898)">
{planes}  </g>
  <text x="72" y="39.5" font-family="-apple-system, BlinkMacSystemFont, Helvetica Neue, sans-serif" font-size="34" font-weight="700" letter-spacing="-0.03em" fill="{ink}">FastDesk</text>
</svg>
'''
    (ROOT / f'assets/github/brand-lockup-{theme}.svg').write_text(lockup)

# Standalone repository card. Keep the wordmark independent of OS theme.
social = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 640">
  <defs>
{defs}  </defs>
  <rect width="1280" height="640" fill="#F6F7FA"/>
  <g transform="translate(672 14) scale(1.18)">
{planes}  </g>
  <g font-family="Helvetica Neue, Helvetica, sans-serif">
    <text x="86" y="284" font-size="110" font-weight="700" letter-spacing="-5" fill="#17181C">FastDesk</text>
    <text x="91" y="361" font-size="42" fill="#41434A">Open-source remote desktop</text>
    <text x="92" y="448" font-size="24" fill="#636571">Windows · macOS · iOS · iPadOS · Android</text>
  </g>
</svg>
'''
render(social, 1280, ROOT / 'assets/github/social-preview.png', 640)
