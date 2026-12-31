package tinydroid;

import android.content.*;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.*;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;

/** One picture explicitly pasted into the app in front. Nothing is added to shared storage. */
public final class ClipboardImage extends ContentProvider {
    static final String AUTH = "tinydroid.clipboard";
    private static final File DIR = new File("/data/system");
    private static Uri address;
    private static File picture;
    private static String app;

    /** Called only with the name of a private file the host has already written. */
    static void paste(String id) {
        if (!id.matches("[0-9a-f]{32}")) return;
        File f = new File(DIR, "tdclip-" + id + ".png");
        if (!f.isFile() || f.length() == 0 || f.length() > 32L * 1024 * 1024) return;
        Uri u = Uri.parse("content://" + AUTH + "/" + id);
        synchronized (ClipboardImage.class) {
            // An old URI must never refer to a different picture.
            File[] old = DIR.listFiles((d, n) -> n.matches("tdclip-[0-9a-f]{32}\\.png"));
            if (old != null) for (File x : old) if (!x.equals(f)) x.delete();
            address = u; picture = f; app = Pm.get().app.packageName;
        }
        ClipDescription desc = new ClipDescription("Image", new String[] { "image/png" });
        Misc.Clip.picture(new ClipData(desc, new ClipData.Item(u)));
        // An editor that declares support for pictures gets the usual input-method operation.
        // Otherwise a physical paste shortcut is delivered and the clip is available to the app.
        if (!Misc.Ime.picture(u, desc)) Wm.pasteKey();
    }

    static synchronized void changed(ClipData c) {
        if (picture == null || c != null && c.getItemCount() != 0 && address.equals(c.getItemAt(0).getUri())) return;
        picture.delete(); address = null; picture = null; app = null;
    }
    private File allowed(Uri u) throws FileNotFoundException {
        String p = getCallingPackageUnchecked();
        synchronized (ClipboardImage.class) {
            if (picture == null || !u.equals(address) || (Binder.getCallingUid() != 1000 && Binder.getCallingUid() != Pm.UID) || p != null && !p.equals(app) && !p.equals("android")) throw new FileNotFoundException("No clipboard image at this address");
            return picture;
        }
    }
    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri u) { try { allowed(u); return "image/png"; } catch (FileNotFoundException e) { return null; } }
    @Override public Cursor query(Uri u, String[] projection, String selection, String[] args, String sort) {
        String[] columns = projection == null ? new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE } : projection;
        MatrixCursor c = new MatrixCursor(columns);
        try {
            File f = allowed(u); MatrixCursor.RowBuilder row = c.newRow();
            for (String col : columns) row.add(col.equals(OpenableColumns.DISPLAY_NAME) ? "clipboard.png" : col.equals(OpenableColumns.SIZE) ? f.length() : null);
        } catch (FileNotFoundException e) { }
        return c;
    }
    @Override public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new FileNotFoundException("Clipboard images are read-only");
        return ParcelFileDescriptor.open(allowed(u), ParcelFileDescriptor.MODE_READ_ONLY);
    }
    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
}
