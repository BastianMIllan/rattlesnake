# same.py CART.txt NATIVE.txt : compares the last picture of every gametic
import sys
a={};b={}
for l in open(sys.argv[1]): f,g,w,h=l.split(); a[int(g)]=(h,int(f))
for l in open(sys.argv[2],errors='replace'):
    if l[0]=='@': g,h=l[1:].split(); b[int(g)]=h
c=sorted(set(a)&set(b))[:-1]; bad=[g for g in c if a[g][0]!=b[g]]
print("tics:",bad[:60])
print(len(c),"game tics compared,",len(bad),"different",("first at gametic %d, picture %d"%(bad[0],a[bad[0]][1]) if bad else ""))
