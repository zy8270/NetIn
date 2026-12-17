package io.netin.host;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.file.Path;
import java.security.SecureRandom;

// ABI fixture for the desktop build of the same JNI entry points as HostService.kt.
public class Native {
    static native boolean start(String home, String root, String bin, byte[] key, String setup, String device);
    static native void stop();

    public static void main(String[] args) throws Exception {
        System.load(Path.of("target/debug/libnetin.so").toAbsolutePath().toString());
        byte[] key = new byte[32];
        new SecureRandom().nextBytes(key);
        BufferedReader input = new BufferedReader(new InputStreamReader(System.in));
        String setup = input.readLine();
        String device = input.readLine();
        Share.storage = Path.of(args[0], "primary");
        java.nio.file.Files.createDirectory(Share.storage);
        String cmd;
        while ((cmd=input.readLine())!=null) {
            if ("stop".equals(cmd)) {
                stop();
                System.out.println("stopped");
                break;
            }
            System.out.println(start(args[0]+"/state",args[0]+"/share",args[0]+"/bin",key,setup,device));
        }
    }
}

class Share {
    static Path storage;
    public static String dispatch(String input) {
        if (input.contains("storage")) {
            if (!java.nio.file.Files.exists(storage.resolve(".grant"))) return "{}";
            return "{\"ok\":true,\"root\":\"" + storage + "\"}";
        }
        return "{\"ok\":true,\"items\":[]}";
    }
}
