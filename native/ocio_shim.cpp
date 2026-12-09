// CheckMate: small C interface on top of OpenColorIO, called from src/ocio.rs.
//
// Only a few operations are exposed: open a config, describe it (JSON), and apply to floating-point RGB pixels a
// color space -> color space or color space -> display / view conversion. CheckMate then samples these
// conversions into its own curves and 3D LUTs (see src/color_ocio.rs): OCIO isn't called while displaying.

#include <OpenColorIO/OpenColorIO.h>

#include <cstdio>
#include <cstring>
#include <memory>
#include <sstream>
#include <string>

namespace OCIO = OCIO_NAMESPACE;

struct cm_ocio
{
    OCIO::ConstConfigRcPtr config;
};

namespace
{

void set_err(char * err, size_t len, const char * msg)
{
    if (err && len)
    {
        std::snprintf(err, len, "%s", msg);
    }
}

void json_str(std::ostringstream & o, const char * s)
{
    o << '"';
    for (const char * p = s ? s : ""; *p; ++p)
    {
        const unsigned char c = static_cast<unsigned char>(*p);
        switch (c)
        {
            case '"': o << "\\\""; break;
            case '\\': o << "\\\\"; break;
            case '\n': o << "\\n"; break;
            case '\r': o << "\\r"; break;
            case '\t': o << "\\t"; break;
            default:
                if (c < 0x20)
                {
                    char buf[8];
                    std::snprintf(buf, sizeof(buf), "\\u%04x", c);
                    o << buf;
                }
                else
                {
                    o << *p;
                }
        }
    }
    o << '"';
}

const char * encoding_or_family(const OCIO::ConstColorSpaceRcPtr & cs)
{
    const char * e = cs->getEncoding();
    return e ? e : "";
}

bool view_is_raw(const OCIO::ConstConfigRcPtr & cfg, const char * display, const char * view)
{
    std::string csn = cfg->getDisplayViewColorSpaceName(display, view);
    if (csn == "<USE_DISPLAY_NAME>")
    {
        csn = display;
    }
    if (csn.empty())
    {
        return false;
    }
    OCIO::ConstColorSpaceRcPtr cs = cfg->getColorSpace(csn.c_str());
    return cs && cs->isData();
}

int apply(const OCIO::ConstProcessorRcPtr & proc, float * rgb, size_t npix, int * is_noop)
{
    if (is_noop)
    {
        *is_noop = proc->isNoOp() ? 1 : 0;
    }
    if (npix == 0 || !rgb)
    {
        return 0;
    }
    OCIO::ConstCPUProcessorRcPtr cpu = proc->getOptimizedCPUProcessor(OCIO::OPTIMIZATION_DEFAULT);
    // in chunks: the image is described as a single row, whose width is limited
    const size_t chunk = 1 << 20;
    for (size_t o = 0; o < npix; o += chunk)
    {
        const size_t n = (npix - o) < chunk ? (npix - o) : chunk;
        OCIO::PackedImageDesc img(rgb + o * 3, static_cast<long>(n), 1, 3);
        cpu->apply(img);
    }
    return 0;
}

} // namespace

extern "C" {

// Opens a config: path of a .ocio file or "ocio://…" URI (configs built into OCIO).
cm_ocio * cm_ocio_open(const char * path, char * err, size_t errlen)
{
    try
    {
        OCIO::ConstConfigRcPtr cfg = OCIO::Config::CreateFromFile(path);
        cfg->validate();
        cm_ocio * h = new cm_ocio;
        h->config = cfg;
        return h;
    }
    catch (const std::exception & e)
    {
        set_err(err, errlen, e.what());
    }
    catch (...)
    {
        set_err(err, errlen, "unknown error");
    }
    return nullptr;
}

void cm_ocio_close(cm_ocio * h)
{
    delete h;
}

// Clears the config's processor cache (OCIO keeps a processor after each conversion asked for).
void cm_ocio_clear_cache(cm_ocio * h)
{
    // non-const method, but it only touches the cache, guarded by an OCIO mutex
    std::const_pointer_cast<OCIO::Config>(h->config)->clearProcessorCache();
}

const char * cm_ocio_version()
{
    return OCIO::GetVersion();
}

// The config described as JSON (free with cm_ocio_free_str).
char * cm_ocio_describe(cm_ocio * h, char * err, size_t errlen)
{
    try
    {
        const OCIO::ConstConfigRcPtr & cfg = h->config;
        std::ostringstream o;
        o << "{\"name\":";
        json_str(o, cfg->getName());
        o << ",\"colorspaces\":[";
        // scene and display color spaces: an HDR (PQ, HLG) or video file is encoded for a display
        const OCIO::SearchReferenceSpaceType ref = OCIO::SEARCH_REFERENCE_SPACE_ALL;
        const int ncs = cfg->getNumColorSpaces(ref, OCIO::COLORSPACE_ACTIVE);
        bool first_cs = true;
        for (int i = 0; i < ncs; ++i)
        {
            const char * name = cfg->getColorSpaceNameByIndex(ref, OCIO::COLORSPACE_ACTIVE, i);
            OCIO::ConstColorSpaceRcPtr cs = cfg->getColorSpace(name);
            if (!cs)
            {
                continue;
            }
            if (!first_cs)
            {
                o << ',';
            }
            first_cs = false;
            o << "{\"name\":";
            json_str(o, cs->getName());
            o << ",\"aliases\":[";
            for (size_t a = 0; a < cs->getNumAliases(); ++a)
            {
                if (a)
                {
                    o << ',';
                }
                json_str(o, cs->getAlias(a));
            }
            o << "],\"encoding\":";
            json_str(o, encoding_or_family(cs));
            o << ",\"family\":";
            json_str(o, cs->getFamily());
            o << ",\"data\":" << (cs->isData() ? "true" : "false") << '}';
        }
        o << "],\"roles\":[";
        for (int i = 0; i < cfg->getNumRoles(); ++i)
        {
            if (i)
            {
                o << ',';
            }
            o << '[';
            json_str(o, cfg->getRoleName(i));
            o << ',';
            json_str(o, cfg->getRoleColorSpace(i));
            o << ']';
        }
        o << "],\"displays\":[";
        bool first = true;
        for (int d = 0; d < cfg->getNumDisplays(); ++d)
        {
            const char * display = cfg->getDisplay(d);
            if (!first)
            {
                o << ',';
            }
            first = false;
            o << "{\"name\":";
            json_str(o, display);
            o << ",\"views\":[";
            for (int v = 0; v < cfg->getNumViews(display); ++v)
            {
                const char * view = cfg->getView(display, v);
                if (v)
                {
                    o << ',';
                }
                o << "{\"name\":";
                json_str(o, view);
                o << ",\"raw\":" << (view_is_raw(cfg, display, view) ? "true" : "false") << '}';
            }
            o << "]}";
        }
        o << "],\"default_display\":";
        json_str(o, cfg->getDefaultDisplay());
        o << ",\"default_view\":";
        json_str(o, cfg->getDefaultView(cfg->getDefaultDisplay()));
        o << '}';
        const std::string s = o.str();
        char * out = new char[s.size() + 1];
        std::memcpy(out, s.c_str(), s.size() + 1);
        return out;
    }
    catch (const std::exception & e)
    {
        set_err(err, errlen, e.what());
    }
    catch (...)
    {
        set_err(err, errlen, "unknown error");
    }
    return nullptr;
}

void cm_ocio_free_str(char * s)
{
    delete[] s;
}

// Color space -> color space, in place (interleaved float RGB). 0 = success.
int cm_ocio_apply_cs(cm_ocio * h, const char * src, const char * dst, float * rgb, size_t npix, int * is_noop,
                     char * err, size_t errlen)
{
    try
    {
        return apply(h->config->getProcessor(src, dst), rgb, npix, is_noop);
    }
    catch (const std::exception & e)
    {
        set_err(err, errlen, e.what());
    }
    catch (...)
    {
        set_err(err, errlen, "unknown error");
    }
    return 1;
}

// Color space -> display / view (or the reverse if `inverse`), in place. 0 = success.
int cm_ocio_apply_view(cm_ocio * h, const char * src, const char * display, const char * view, int inverse,
                       float * rgb, size_t npix, int * is_noop, char * err, size_t errlen)
{
    try
    {
        OCIO::DisplayViewTransformRcPtr t = OCIO::DisplayViewTransform::Create();
        t->setSrc(src);
        t->setDisplay(display);
        t->setView(view);
        if (inverse)
        {
            t->setDirection(OCIO::TRANSFORM_DIR_INVERSE);
        }
        return apply(h->config->getProcessor(t), rgb, npix, is_noop);
    }
    catch (const std::exception & e)
    {
        set_err(err, errlen, e.what());
    }
    catch (...)
    {
        set_err(err, errlen, "unknown error");
    }
    return 1;
}

// View transform `vt` of the config, scene reference -> display reference, in place. 0 = success.
int cm_ocio_apply_vt(cm_ocio * h, const char * vt, float * rgb, size_t npix, char * err, size_t errlen)
{
    try
    {
        OCIO::ConstViewTransformRcPtr v = h->config->getViewTransform(vt);
        if (!v)
        {
            throw OCIO::Exception("view transform not found");
        }
        OCIO::ConstTransformRcPtr t = v->getTransform(OCIO::VIEWTRANSFORM_DIR_FROM_REFERENCE);
        if (!t)
        {
            throw OCIO::Exception("view transform without from_reference");
        }
        return apply(h->config->getProcessor(t), rgb, npix, nullptr);
    }
    catch (const std::exception & e)
    {
        set_err(err, errlen, e.what());
    }
    catch (...)
    {
        set_err(err, errlen, "unknown error");
    }
    return 1;
}

// Color space given by the config's file rules (file_rules) for a path.
// 1 = found (name written to `out`); 0 = only the default rule applies (or error).
int cm_ocio_file_rule(cm_ocio * h, const char * path, char * out, size_t outlen)
{
    try
    {
        if (h->config->filepathOnlyMatchesDefaultRule(path))
        {
            return 0;
        }
        const char * cs = h->config->getColorSpaceFromFilepath(path);
        if (!cs || !*cs)
        {
            return 0;
        }
        std::snprintf(out, outlen, "%s", cs);
        return 1;
    }
    catch (...)
    {
    }
    return 0;
}

} // extern "C"
