package wacos.music;

import java.lang.instrument.*;
import java.security.*;
import java.lang.reflect.Method;
import java.util.concurrent.atomic.AtomicBoolean;
import java.lang.invoke.*;
import java.nio.*;
import org.objectweb.asm.*;
import com.sun.jna.Pointer;
import com.sun.jna.platform.win32.*;

public final class Timeline {
    private static final String PLAYER = "com/simpmusic/media_jvm/mpv/f";
    private static final String HASH = "8bc0bc65e4b08a07bc9e7914e45e5d705af155f71f80fb681435b260e3b9b85a";
    private static volatile Object player;
    private static final AtomicBoolean started = new AtomicBoolean();

    public static void premain(String args, Instrumentation instrumentation) {
        if (System.getProperty("sun.java.command", "").startsWith("com.maxrave.simpmusic.MainKt")) instrumentation.addTransformer(new ClassFileTransformer() {
            public byte[] transform(ClassLoader loader, String name, Class<?> type,
                                    ProtectionDomain domain, byte[] bytes) {
                if (!PLAYER.equals(name)) return null;
                try {
                    byte[] hash = MessageDigest.getInstance("SHA-256").digest(bytes);
                    if (!java.util.HexFormat.of().formatHex(hash).equals(HASH)) return null;
                    ClassReader reader = new ClassReader(bytes);
                    ClassWriter writer = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
                    reader.accept(new ClassVisitor(Opcodes.ASM9, writer) {
                        public MethodVisitor visitMethod(int access, String method, String desc, String sig, String[] errors) {
                            MethodVisitor mv = super.visitMethod(access, method, desc, sig, errors);
                            if (!method.equals("<init>")) return mv;
                            return new MethodVisitor(Opcodes.ASM9, mv) {
                                public void visitInsn(int opcode) {
                                    if (opcode == Opcodes.RETURN) {
                                        super.visitVarInsn(Opcodes.ALOAD, 0);
                                        super.visitMethodInsn(Opcodes.INVOKESTATIC, "wacos/music/Timeline", "observe", "(Ljava/lang/Object;)V", false);
                                    }
                                    super.visitInsn(opcode);
                                }
                            };
                        }
                    }, 0);
                    return writer.toByteArray();
                } catch (Exception unsupported) { return null; }
            }
        });
    }

    public static void observe(Object next) {
        player = next;
        if (!started.compareAndSet(false, true)) return;
        Thread worker = new Thread(Timeline::publish, "WacOS playback clock");
        worker.setDaemon(true);
        worker.start();
    }

    // One local, page-file-backed mapping. No network, song metadata or disk polling.
    private static void publish() {
        Kernel32 k = Kernel32.INSTANCE;
        WinNT.HANDLE handle = k.CreateFileMapping(WinBase.INVALID_HANDLE_VALUE, null, 4, 0, 32, "Local\\WacOSSimpMusicClock1");
        if (handle == null) return;
        Pointer view = k.MapViewOfFile(handle, 6, 0, 0, 32);
        try {
            if (view == null) return;
            ByteBuffer buffer = view.getByteBuffer(0, 32);
            VarHandle words = MethodHandles.byteBufferViewVarHandle(long[].class, ByteOrder.LITTLE_ENDIAN);
            Class<?> type = player.getClass();
            Method position = type.getMethod("m"), duration = type.getMethod("n"), seek = type.getMethod("a", long.class);
            Method item = type.getMethod("q");
            words.setVolatile(buffer, 16, 0L);
            long previous = -1;
            while (true) {
                Object current = player;
                long length = (long) duration.invoke(current);
                long pos = (long) position.invoke(current);
                int track = System.identityHashCode(item.invoke(current));
                long request = (long) words.getAndSet(buffer, 16, 0L);
                if (length > 0 && length <= 86400000 && pos >= 0 && track != 0) {
                    long target = request & 0xffffffffL;
                    if ((int)(request >>> 32) == track && target <= length) {
                        seek.invoke(current, target);
                        pos = (long) position.invoke(current);
                    }
                    words.setVolatile(buffer, 0, (length << 32) | Math.min(pos, length));
                    words.setVolatile(buffer, 8, ((long)track << 32) | Integer.toUnsignedLong(k.GetTickCount()));
                } else {
                    words.setVolatile(buffer, 8, 0L);
                }
                Thread.sleep(previous == pos ? 150 : 60);
                previous = pos;
            }
        } catch (ReflectiveOperationException | InterruptedException ignored) {
            // Fall back to the Windows session if this player becomes unavailable.
        } finally {
            if (view != null) k.UnmapViewOfFile(view);
            k.CloseHandle(handle);
        }
    }
}
