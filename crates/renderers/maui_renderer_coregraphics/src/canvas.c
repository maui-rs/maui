// MAUI canvas commands are in device pixels with a top-left origin.
#include <CoreGraphics/CoreGraphics.h>
#include <math.h>
#include <stdint.h>

static void shape(CGContextRef c, CGFloat x, CGFloat y, CGFloat w, CGFloat h, const float *r) {
    if (w <= 0 || h <= 0) return;
    CGFloat limit = fmin(w, h) / 2;
    CGFloat tl = fmin(r[0], limit), tr = fmin(r[1], limit);
    CGFloat br = fmin(r[2], limit), bl = fmin(r[3], limit);
    CGContextMoveToPoint(c, x + tl, y);
    CGContextAddArcToPoint(c, x+w, y, x+w, y+h, tr);
    CGContextAddArcToPoint(c, x+w, y+h, x, y+h, br);
    CGContextAddArcToPoint(c, x, y+h, x, y, bl);
    CGContextAddArcToPoint(c, x, y, x+w, y, tl);
    CGContextClosePath(c);
}

static void paint(CGContextRef c, CGRect bounds, const float *color, const float *e,
                  int mode, CGFloat x, CGFloat y) {
    const float *p = e + 8;
    CGFloat w = bounds.size.width, h = bounds.size.height;
    if (mode == 1 || mode == 2) {
        CGFloat norm = p[0]*p[0] + p[1]*p[1];
        if (norm <= 0) return;
        CGFloat off = p[2] + p[0]*x + p[1]*y;
        if (p[3] == 1) {
            // Rotate the clipped area onto the gradient axis. Adjacent fills
            // keep translucent stops independent at a hard edge.
            CGContextRotateCTM(c,atan2(p[1],p[0]));
            CGRect clip = CGContextGetClipBoundingBox(c);
            CGFloat edge = fmax(CGRectGetMinX(clip),fmin(CGRectGetMaxX(clip),-off/sqrt(norm)));
            CGContextSetShouldAntialias(c,false);
            CGContextFillRect(c,CGRectMake(clip.origin.x,clip.origin.y,edge-clip.origin.x,clip.size.height));
            CGContextSetRGBFillColor(c,e[4],e[5],e[6],e[7]);
            CGContextFillRect(c,CGRectMake(edge,clip.origin.y,CGRectGetMaxX(clip)-edge,clip.size.height));
            return;
        }
        CGPoint start = CGPointMake(-off*p[0]/norm, -off*p[1]/norm);
        CGPoint end = CGPointMake((1-off)*p[0]/norm, (1-off)*p[1]/norm);
        CGFloat values[8] = { color[0],color[1],color[2],color[3], e[4],e[5],e[6],e[7] };
        CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGGradientRef g = CGGradientCreateWithColorComponents(rgb,values,NULL,2);
        CGContextDrawLinearGradient(c,g,start,end,
            kCGGradientDrawsBeforeStartLocation | kCGGradientDrawsAfterEndLocation);
        CGGradientRelease(g);
        CGColorSpaceRelease(rgb);
    } else if (mode == 3) {
        CGFloat step = fmax(1., p[1]) * M_SQRT2;
        CGContextSetRGBStrokeColor(c,color[0],color[1],color[2],color[3]);
        CGContextSetLineWidth(c, p[0]);
        for (CGFloat a = -fmod(x+y,step); a <= w + h + step; a += step) {
            CGContextMoveToPoint(c,a,0);
            CGContextAddLineToPoint(c,a-h,h);
        }
        CGContextStrokePath(c);
    } else if (mode == 4) {
        CGFloat s = fmax(1., p[0]);
        for (CGFloat j = -fmod(y,2*s); j < h; j += 2*s)
            for (CGFloat i = -fmod(x,2*s); i < w; i += 2*s) {
                CGContextFillRect(c, CGRectMake(i,j,s,s));
                CGContextFillRect(c, CGRectMake(i+s,j+s,s,s));
            }
    } else {
        CGContextFillRect(c,bounds);
    }
}

// Quartz can defer a draw beyond the Rust frame's lifetime. Keep a single
// immutable provider per resident tile, independent of the scene arena.
CGImageRef maui_cg_image(uint32_t w, uint32_t h, uint32_t channels, const uint8_t *bytes, bool gray) {
    CFIndex len = (CFIndex)w * h * channels;
    CFDataRef data = CFDataCreate(NULL, bytes, len);
    if (gray && data && channels == 4) {
        CFMutableDataRef toned = CFDataCreateMutableCopy(NULL, len, data);
        CFRelease(data);
        if (!toned) return NULL;
        uint8_t *p = CFDataGetMutableBytePtr(toned);
        for (CFIndex i=0; i<len; i+=4) {
            uint8_t luma = (54*p[i]+183*p[i+1]+19*p[i+2])>>8;
            p[i] = p[i+1] = p[i+2] = luma;
        }
        data = toned;
    }
    if (!data) return NULL;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
    CFRelease(data);
    if (!provider) return NULL;
    CGImageRef image;
    if (channels == 1) {
        CGFloat decode[] = {1,0};
        image = CGImageMaskCreate(w,h,8,8,w,provider,decode,true);
    } else {
        CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        image = CGImageCreate(w,h,8,32,w*4,rgb,kCGImageAlphaLast|kCGBitmapByteOrder32Big,
                              provider,NULL,true,kCGRenderingIntentDefault);
        CGColorSpaceRelease(rgb);
    }
    CGDataProviderRelease(provider);
    return image;
}

static void mask(CGContextRef c, CGRect bounds, CGImageRef image) {
    CGContextTranslateCTM(c,0,bounds.size.height);
    CGContextScaleCTM(c,1,-1);
    CGContextClipToMask(c,bounds,image);
    CGContextScaleCTM(c,1,-1);
    CGContextTranslateCTM(c,0,-bounds.size.height);
}

void maui_cg_draw(CGContextRef c, float scale, const float *v, const float *e, CGImageRef image) {
    const float *color = v + 4;
    CGFloat w = v[2], h = v[3];
    CGRect rect = CGRectMake(0,0,w,h);
    int tag = (int)v[8], mode = (int)v[10];
    CGContextSaveGState(c);
    CGContextScaleCTM(c,1./scale,1./scale);
    // A quad can be split across several disjoint masks. Clip at shared pixel
    // boundaries so Quartz does not blend both halves of a boundary pixel.
    CGFloat left = round(v[12]), top = round(v[13]);
    CGContextClipToRect(c, CGRectMake(left, top, round(v[12]+v[14])-left, round(v[13]+v[15])-top));
    CGContextTranslateCTM(c,v[0],v[1]);
    CGContextSetRGBFillColor(c, color[0],color[1],color[2],color[3]);
    CGContextSetRGBStrokeColor(c, color[0],color[1],color[2],color[3]);
    switch (tag) {
    case -8: // Native view backdrop
        CGContextSetBlendMode(c,kCGBlendModeCopy);
        CGContextFillRect(c,rect);
        break;
    case -1: { // Solid
        if (v[9] <= 0) CGContextFillRect(c,rect);
        else {
            float r[] = { v[9],v[9],v[9],v[9] };
            shape(c,0,0,w,h,r);
            CGContextFillPath(c);
        }
        break;
    }
    case -2: // Rounded or patterned paint
        shape(c,0,0,w,h,e);
        CGContextClip(c);
        paint(c,rect,color,e,mode,0,0);
        break;
    case -3: { // Border with four independent edges
        CGFloat top=e[4], right=e[5], bottom=e[6], left=e[7];
        CGFloat width=fmax(fmax(top,bottom),fmax(left,right));
        float inner[] = { fmax(0,e[0]-fmax(top,left)), fmax(0,e[1]-fmax(top,right)),
                          fmax(0,e[2]-fmax(bottom,right)), fmax(0,e[3]-fmax(bottom,left)) };
        shape(c,0,0,w,h,e);
        shape(c,left,top,w-left-right,h-top-bottom,inner);
        if (mode && width > 0) {
            CGContextEOClip(c);
            CGFloat lengths[] = { 3*width, 2*width };
            CGContextSetLineDash(c,0,lengths,2);
            CGContextSetLineWidth(c,width*2);
            shape(c,0,0,w,h,e);
            CGContextStrokePath(c);
        } else CGContextEOFillPath(c);
        break;
    }
    case -4: { // Shift the source outside the clip so only its shadow is visible.
        CGFloat offset = w + fabs(e[4]) + e[6] + v[10]*6 + 4;
        if (v[11]) {
            shape(c,0,0,w,h,e+8);
            CGContextClip(c);
        }
        CGColorRef shadow = CGColorCreateSRGB(color[0],color[1],color[2],color[3]);
        CGContextSetShadowWithColor(c,CGSizeMake(offset/scale,0),v[10]/scale,shadow);
        CGColorRelease(shadow);
        CGContextSetRGBFillColor(c,0,0,0,1);
        if (v[11]) CGContextAddRect(c,CGRectMake(-offset*1.5,-offset,offset*1.5-1,h+2*offset));
        shape(c,e[4]-offset,e[5],e[6],e[7],e);
        CGContextEOFillPath(c);
        break;
    }
    case -5: // Wavy underline
        CGContextSetLineWidth(c, fmax(v[10],0.5));
        CGContextMoveToPoint(c,0,h/2);
        for (CGFloat x=0.5; x<=w+0.5; x+=0.5)
            CGContextAddLineToPoint(c,x,h/2+sin(x*M_PI/fmax(1,v[9]*2))*v[10]*0.8);
        CGContextStrokePath(c);
        break;
    case -6: { // Text masks, SVGs and color images
        if (!image) break;
        CGContextConcatCTM(c,CGAffineTransformMake(e[8],e[9],e[10],e[11],0,0));
        shape(c,0,0,w,h,e);
        CGContextClip(c);
        if (mode==2) {
            mask(c, rect, image);
            CGContextFillRect(c,rect);
        } else {
            CGContextSetAlpha(c,color[3]);
            CGContextTranslateCTM(c,0,h);
            CGContextScaleCTM(c,1,-1);
            CGContextDrawImage(c,rect,image);
        }
        break;
    }
    case -7: // Alpha coverage of a path tile
        if (image) {
            mask(c,rect,image);
            paint(c,rect,color,e,mode,e[0],e[1]);
        }
        break;
    }
    CGContextRestoreGState(c);
}
