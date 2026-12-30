package com.eadxmz.ferrodeck;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.util.List;

/** Read-only ContentProvider exposing downloaded FerroDeck-*.apk updates to PackageInstaller. */
public final class UpdateFileProvider extends ContentProvider {
    public static final String AUTHORITY = "com.eadxmz.ferrodeck.updateprovider";
    public static final String APK_MIME = "application/vnd.android.package-archive";

    public static Uri getUriForApk(File f) {
        return new Uri.Builder().scheme("content").authority(AUTHORITY).appendPath(f.getName()).build();
    }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri u) { return resolve(u) != null ? APK_MIME : null; }

    @Override
    public Cursor query(Uri u, String[] proj, String sel, String[] args, String sort) {
        File f = resolve(u);
        String[] cols = (proj != null && proj.length > 0) ? proj : new String[]{ OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        MatrixCursor c = new MatrixCursor(cols, f != null ? 1 : 0);
        if (f != null) {
            Object[] row = new Object[cols.length];
            for (int i = 0; i < cols.length; i++) {
                row[i] = OpenableColumns.DISPLAY_NAME.equals(cols[i]) ? f.getName()
                        : (OpenableColumns.SIZE.equals(cols[i]) ? f.length() : null);
            }
            c.addRow(row);
        }
        return c;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
        File f = resolve(u);
        if (!"r".equals(mode) || f == null || !f.isFile()) throw new FileNotFoundException(String.valueOf(u));
        return ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    private File resolve(Uri u) {
        if (u == null || getContext() == null || !AUTHORITY.equals(u.getAuthority())) return null;
        List<String> seg = u.getPathSegments();
        if (seg == null || seg.size() != 1) return null;
        String name = seg.get(0);
        if (name == null || !name.matches("FerroDeck-[A-Za-z0-9._-]+\\.apk")) return null;
        File dir = new File(getContext().getFilesDir(), "updates");
        File f = new File(dir, name);
        return f.isFile() ? f : null;
    }

    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
}
