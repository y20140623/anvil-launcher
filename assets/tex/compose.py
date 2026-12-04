#!/usr/bin/env python3
# 用游戏 jar 里提取的真实贴图，渲染等距（isometric）立体草方块图标
from PIL import Image

S = 16  # 贴图分辨率
# 顶面贴图是灰度蒙版，游戏内按生物群系草色染色；这里用默认平原草色乘上去
GRAss_TINT = (96, 161, 60)
top_gray = Image.open('grass_top.png').convert('L').resize((S, S), Image.NEAREST)
top = Image.new('RGB', (S, S))
tp = top.load(); gp = top_gray.load()
for y in range(S):
    for x in range(S):
        g = gp[x, y] / 255
        tp[x, y] = (int(GRAss_TINT[0] * g), int(GRAss_TINT[1] * g), int(GRAss_TINT[2] * g))
side = Image.open('grass_side.png').convert('RGB').resize((S, S), Image.NEAREST)

W, H = 128, 128
canvas = Image.new('RGBA', (W, H), (0, 0, 0, 0))
px = canvas.load()

# 立体立方体顶点（128 画布内的等距投影）
T = (64, 16); R = (98, 35); B = (64, 54); L = (30, 35)
BL = (64, 98); TL = (30, 79); TR = (98, 79)

def sample(tex, s, t):
    x = min(S - 1, max(0, int(s * (S - 1) + 0.5)))
    y = min(S - 1, max(0, int(t * (S - 1) + 0.5)))
    return tex.getpixel((x, y))

def warp(origin, u, v, tex, shade, quad_bbox):
    ox, oy = origin
    ux, uy = u; vx, vy = v
    det = ux * vy - uy * vx
    x0, y0, x1, y1 = quad_bbox
    for y in range(y0, y1):
        for x in range(x0, x1):
            dx, dy = x - ox, y - oy
            s = (dx * vy - dy * vx) / det
            t = (ux * dy - uy * dx) / det
            if 0 <= s <= 1 and 0 <= t <= 1:
                r, g, b = sample(tex, s, t)
                px[x, y] = (int(r * shade), int(g * shade), int(b * shade), 255)

# 顶面：草皮（最亮）
warp(L, (R[0]-L[0], R[1]-L[1]), (B[0]-L[0], B[1]-L[1]), top, 1.0,
     (L[0], T[1], R[0]+1, B[1]+1))
# 左面：侧面贴图，略暗
warp(L, (B[0]-L[0], B[1]-L[1]), (TL[0]-L[0], TL[1]-L[1]), side, 0.86,
     (L[0], L[1], B[0]+1, BL[1]+1))
# 右面：侧面贴图，最暗
warp(R, (B[0]-R[0], B[1]-R[1]), (TR[0]-R[0], TR[1]-R[1]), side, 0.7,
     (B[0], R[1], R[0]+1, BL[1]+1))

canvas.save('../grass-block.png')
print('saved ../grass-block.png', canvas.size)
