# Makes the board textures in assets/boards (wood and marble from noise: nothing photographed, nothing downloaded).
# Run from the repository root: python scripts/make-boards.py   (needs numpy, scipy and Pillow)
import numpy as np, sys
from scipy.ndimage import zoom, gaussian_filter, map_coordinates
from PIL import Image
N=1280; C=N//8
def noise(rng,shape,fy,fx):
    g=rng.standard_normal((int(shape[0]*fy)+4,int(shape[1]*fx)+4))
    z=zoom(g,(shape[0]/(g.shape[0]-3),shape[1]/(g.shape[1]-3)),order=3)[:shape[0],:shape[1]]
    return z/z.std()
def fbm(rng,shape,f,oct=5,ax=(1,1)):
    s=0;a=1
    for o in range(oct): s=s+a*noise(rng,shape,min(f*ax[0]*2**o,.5),min(f*ax[1]*2**o,.5)); a*=.5
    return s/s.std()
def mix(a,b,t): return a+(b-a)*t[...,None]
def col(h): return np.array([int(h[i:i+2],16) for i in (1,3,5)],float)
def wood(rng,lo,hi,dark,rings=7.0):
    """One plank per square: long grain with a gentle wave, fine pores, flat-sawn arches in some squares."""
    h=w=C; y,x=np.mgrid[0:h,0:w]/C
    cx=rng.uniform(-1.2,2.2); slope=rng.uniform(-.06,.06); arch=rng.uniform(.15,.5)
    warp=.07*fbm(rng,(h,w),.008,3,(.35,1.6))
    d=np.abs(x-cx+slope*y+warp)+arch*.12*(y-rng.uniform(0,1))**2
    r=d*rings+.25*fbm(rng,(h,w),.02,3,(.2,1))
    ring=(r%1.0); ring=np.where(ring<.82,ring/.82,(1-ring)/.18)**1.7     # slow rise, sharp late-wood edge
    ring=gaussian_filter(ring,(1.5,.6))
    fibre=noise(rng,(h,w),.02,.45)*.5+noise(rng,(h,w),.05,.25)*.5
    t=np.clip(.50*ring+.10*fibre+.10*fbm(rng,(h,w),.006,3)+.25,0,1)
    im=mix(lo,hi,1-t)
    pores=np.clip(noise(rng,(h,w),.045,.5)-1.5,0,1.2)
    im=mix(im,dark,np.clip(pores*.22,0,.3))
    mean=im.mean((0,1)); want=lo*.45+hi*.55      # every square keeps the same overall tone: only the grain changes
    return want+(im-mean)*.72
def marble(rng,base,tone,vein,amt,f=.006,warp=1.0):
    n=N; big=fbm(rng,(n,n),f*.6,5); w1=fbm(rng,(n,n),f,5)*warp; w2=fbm(rng,(n,n),f*1.3,5)*warp
    im=mix(base,tone,np.clip(.45+.22*big,0,1))
    y,x=np.mgrid[0:n,0:n]/n
    for k,(fr,wd,a) in enumerate([(3.1,.030,.9),(6.3,.016,.55),(12.,.010,.30)]):
        v=np.abs(np.sin(np.pi*(fr*(x*.8+y*(.6+.2*k))+.33*w1+.22*w2*(k+1)**.5)))
        m=np.exp(-v/wd*.55)*np.clip(.55+.5*noise(rng,(n,n),.006,.006),0,1)
        im=mix(im,vein,np.clip(gaussian_filter(m,.7)*a*amt,0,1))
    return im
def brushed(rng,base,hi):
    n=N; l=noise(rng,(n,n),.5,.012)*.55+noise(rng,(n,n),.5,.004)*.6
    g=fbm(rng,(n,n),.003,2)
    return mix(base,hi,np.clip(.5+.10*l+.10*g,0,1))
def assemble(light,dark,rng,var=.018,gap=.20):
    out=np.zeros((N,N,3))
    for r in range(8):
        for c in range(8):
            s=(r+c)%2==0; src=light if s else dark
            tile=src(r,c)*(1+rng.uniform(-var,var))
            out[r*C:(r+1)*C,c*C:(c+1)*C]=tile
    # hairline joints, so the squares read as inlaid pieces and not as paint
    m=np.zeros((N,N))
    for k in range(1,8): m[k*C-1:k*C+1,:]=1; m[:,k*C-1:k*C+1]=1
    out*=(1-gap*gaussian_filter(m,.6))[...,None]
    return np.clip(out,0,255)
def cut(im,rng):
    """A tile from a random place of the slab, sometimes turned, so neighbours don't continue each other."""
    def f(r,c):
        y,x=rng.integers(0,N-C,2); t=im[y:y+C,x:x+C]
        return np.rot90(t,rng.integers(0,4))
    return f
def save(name,im):
    Image.fromarray(im.astype(np.uint8)).save(f'assets/boards/{name}.webp',quality=86,method=6)
rng=np.random.default_rng(7)
save('walnut',assemble(lambda r,c:wood(rng,col('#d2ab76'),col('#efd5a8'),col('#a97c48'),6),lambda r,c:wood(rng,col('#8a5b38'),col('#ad7a50'),col('#3d2212'),7),rng))
L=marble(rng,col('#f3f1ec'),col('#dcd9d3'),col('#a7a29b'),.8); D=marble(rng,col('#7f9089'),col('#5f736d'),col('#c9d3cd'),.6)
save('marble',assemble(cut(L,rng),cut(D,rng),rng,.012))
L=marble(rng,col('#ecdcb6'),col('#dcc592'),col('#c39a4c'),.55,.0035,.8); D=marble(rng,col('#6f665c'),col('#5c544c'),col('#d9ad52'),.62,.0035,.8)
save('onyx',assemble(cut(L,rng),cut(D,rng),rng,.012))
